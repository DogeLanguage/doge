use std::collections::HashMap;

use crate::ast::{child_funcdefs, lambdas, FrameLayout, FuncDefRef, LambdaRef, Params, Stmt};
use crate::builtins::{NativeSignature, BUILTINS};
use crate::modules::{Program, ProgramFile};
use crate::symbols::{BUILTIN_CLASSES, BUILTIN_FILE};
use crate::token::Span;

/// The kind of function a [`FnInfo`] describes, which decides how it is emitted
/// and dispatched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FnKind {
    /// A direct top-level `such name:`: a static `f_`/`b_` pair, never captures.
    TopLevel,
    /// A nested `such name:` or a lambda: a `c_`/`cb_` pair that may capture
    /// enclosing cells.
    Closure,
    /// An object method: an `mf_`/`mb_` pair, no first-class value, no captures.
    Method,
}

/// One function definition to emit, keyed by `(file_id, span)` (a span alone is
/// not unique across files).
pub(super) struct FnInfo {
    /// Selects name-mangling and scope.
    pub(super) file_id: u32,
    /// The dispatcher id, for functions that can become first-class values
    /// (top-level functions and closures). `None` for methods.
    pub(super) fn_id: Option<u32>,
    pub(super) name: String,
    /// The value parameters the compiled wrapper takes: `self` (methods only),
    /// then each parameter, then the variadic.
    pub(super) params: Vec<String>,
    pub(super) body: Vec<Stmt>,
    /// How the frame holds each name, as the resolver laid it out.
    pub(super) frame: FrameLayout,
    pub(super) kind: FnKind,
}

/// A cloned snapshot of a [`FnInfo`]'s emission-relevant fields, so a body can be
/// emitted while `emit` is mutated without holding a borrow into the analysis.
pub(super) struct FnInfoView {
    pub(super) name: String,
    pub(super) params: Vec<String>,
    pub(super) body: Vec<Stmt>,
    pub(super) frame: FrameLayout,
}

/// One function arm of the generated dispatch table, indexed by `fn_id`.
pub(super) enum ArmSpec {
    /// A top-level function: call its recursion-guarded wrapper (mangled by the
    /// defining file's id). `params` drives the arm's range arity check and its
    /// default/variadic filling.
    TopFunc {
        file_id: u32,
        name: String,
        params: Params,
    },
    /// A closure: call its `c_` wrapper, threading the captured cells first.
    Closure {
        name: String,
        id: u32,
        params: Params,
        captures: usize,
    },
    /// A builtin or stdlib module function used as a value: one runtime
    /// `call_native` with its signature and its `natives` wrapper.
    Native {
        name: String,
        runtime_fn: &'static str,
        signature: NativeSignature,
    },
    /// A class name used as a value: call the class's constructor. `name` resolves
    /// to the class in `file_id`, whose `init` header drives the arm's arity check.
    Ctor { file_id: u32, name: String },
}

/// The whole-script function analysis: per-definition capture info, the
/// dispatcher registry, and the name→id lookups for value construction.
pub(super) struct Analysis {
    pub(super) fn_info: HashMap<(u32, Span), FnInfo>,
    pub(super) registry: Vec<ArmSpec>,
    pub(super) top_func_ids: HashMap<(u32, String), u32>,
    /// Each builtin's dispatcher id, by its position in `BUILTINS`.
    pub(super) builtin_ids: Vec<u32>,
    pub(super) module_fn_ids: HashMap<(String, String), u32>,
    /// (file_id, class name) → the dispatcher id of that class's constructor arm,
    /// for a class name materialized as a value.
    pub(super) ctor_ids: HashMap<(u32, String), u32>,
}

struct Analyzer {
    fn_info: HashMap<(u32, Span), FnInfo>,
    registry: Vec<ArmSpec>,
    top_func_ids: HashMap<(u32, String), u32>,
    next_id: u32,
}

impl Analyzer {
    /// Record one function definition in file `file_id`, assign its dispatcher
    /// id, and recurse into its nested functions.
    fn analyze(&mut self, file_id: u32, def: FuncDefRef, kind: FnKind) {
        let mut params = Vec::new();
        if kind == FnKind::Method {
            params.push("self".to_string());
        }
        params.extend(def.params.binding_names());

        let fn_id = match kind {
            FnKind::Method => None,
            FnKind::TopLevel => {
                let id = self.next_id;
                self.next_id += 1;
                self.registry.push(ArmSpec::TopFunc {
                    file_id,
                    name: def.name.to_string(),
                    params: def.params.clone(),
                });
                self.top_func_ids
                    .insert((file_id, def.name.to_string()), id);
                Some(id)
            }
            FnKind::Closure => Some(self.closure_arm(def.name, def.params, def.frame)),
        };

        for child in child_funcdefs(def.body) {
            self.analyze(file_id, child, FnKind::Closure);
        }
        self.fn_info.insert(
            (file_id, def.span),
            FnInfo {
                file_id,
                fn_id,
                name: def.name.to_string(),
                params,
                body: def.body.to_vec(),
                frame: def.frame.clone(),
                kind,
            },
        );
    }

    /// The next id, for a closure's arm.
    fn closure_arm(&mut self, name: &str, params: &Params, frame: &FrameLayout) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.registry.push(ArmSpec::Closure {
            name: name.to_string(),
            id,
            params: params.clone(),
            captures: frame.captures.len(),
        });
        id
    }

    /// Record a lambda in `file`: a closure whose body returns its
    /// expression.
    fn analyze_lambda(&mut self, file: &ProgramFile, lambda: LambdaRef) {
        let file_id = file.file_id;
        let module = (file_id != 0).then_some(file.shown_path.as_str());
        let name = lambda.label(module);
        let id = self.closure_arm(&name, lambda.params, lambda.frame);
        self.fn_info.insert(
            (file_id, lambda.span),
            FnInfo {
                file_id,
                fn_id: Some(id),
                name,
                params: lambda.params.binding_names(),
                body: lambda.body_stmts(),
                frame: lambda.frame.clone(),
                kind: FnKind::Closure,
            },
        );
    }

    /// Analyze every function in one file: its top-level functions, its object
    /// methods, the closures nested directly in its top-level blocks, and its
    /// lambdas.
    fn analyze_file(&mut self, file: &ProgramFile) {
        let file_id = file.file_id;
        for def in file.script.stmts.iter().filter_map(FuncDefRef::of) {
            self.analyze(file_id, def, FnKind::TopLevel);
        }
        for stmt in &file.script.stmts {
            if let Stmt::ObjDef { methods, .. } = stmt {
                for def in methods.iter().filter_map(FuncDefRef::of) {
                    self.analyze(file_id, def, FnKind::Method);
                }
            }
        }
        // Functions nested inside a top-level block are closures too.
        for stmt in &file.script.stmts {
            if matches!(
                stmt,
                Stmt::If { .. } | Stmt::For { .. } | Stmt::While { .. } | Stmt::Try { .. }
            ) {
                for def in child_funcdefs(std::slice::from_ref(stmt)) {
                    self.analyze(file_id, def, FnKind::Closure);
                }
            }
        }
        for lambda in lambdas(&file.script.stmts) {
            self.analyze_lambda(file, lambda);
        }
    }
}

/// Walk every file in the program and build the function analysis: capture info
/// per definition, the dispatcher registry, and the name→id lookups. The entry
/// (file 0) is analyzed first so its ids are unchanged from the single-file case.
pub(super) fn analyze_program(program: &Program) -> Analysis {
    let mut analyzer = Analyzer {
        fn_info: HashMap::new(),
        registry: Vec::new(),
        top_func_ids: HashMap::new(),
        next_id: 0,
    };

    for file in &program.files {
        analyzer.analyze_file(file);
    }

    // Builtins as first-class values, then stdlib module functions. Their ids
    // follow every user function so user function ids stay stable.
    let mut builtin_ids = Vec::new();
    for builtin in BUILTINS {
        let id = analyzer.next_id;
        analyzer.next_id += 1;
        analyzer.registry.push(ArmSpec::Native {
            name: builtin.name.to_string(),
            runtime_fn: builtin.runtime_fn,
            signature: builtin.signature(),
        });
        builtin_ids.push(id);
    }
    // A stdlib module can be imported by several files; its runtime functions
    // need one arm each, keyed by the canonical module name.
    let mut module_fn_ids = HashMap::new();
    for file in &program.files {
        for (module_name, module) in &file.stdlib_imports {
            if module_fn_ids
                .keys()
                .any(|(m, _): &(String, String)| m == module_name)
            {
                continue;
            }
            for func in module.funcs {
                let id = analyzer.next_id;
                analyzer.next_id += 1;
                analyzer.registry.push(ArmSpec::Native {
                    name: format!("{module_name}.{}", func.name),
                    runtime_fn: func.runtime_fn,
                    signature: func.signature(),
                });
                module_fn_ids.insert((module_name.clone(), func.name.to_string()), id);
            }
        }
    }

    // Class constructors as first-class values, one arm per class in file-then-
    // source order (matching `ProgramIndex::classes`). Their ids follow every function
    // and module arm so all earlier ids stay stable.
    let mut ctor_ids = HashMap::new();
    for file in &program.files {
        for stmt in &file.script.stmts {
            if let Stmt::ObjDef { name, .. } = stmt {
                let id = analyzer.next_id;
                analyzer.next_id += 1;
                analyzer.registry.push(ArmSpec::Ctor {
                    file_id: file.file_id,
                    name: name.clone(),
                });
                ctor_ids.insert((file.file_id, name.clone()), id);
            }
        }
    }
    for name in BUILTIN_CLASSES {
        let id = analyzer.next_id;
        analyzer.next_id += 1;
        analyzer.registry.push(ArmSpec::Ctor {
            file_id: BUILTIN_FILE,
            name: name.to_string(),
        });
        ctor_ids.insert((BUILTIN_FILE, name.to_string()), id);
    }

    Analysis {
        fn_info: analyzer.fn_info,
        registry: analyzer.registry,
        top_func_ids: analyzer.top_func_ids,
        builtin_ids,
        module_fn_ids,
        ctor_ids,
    }
}
