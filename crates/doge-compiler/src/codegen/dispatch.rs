use super::*;
use crate::builtins::NativeSignature;

impl Codegen {
    /// The program's call tables: a `static DISPATCH` the runtime's `Dispatch`
    /// routes every method call and every call through a value with, one arm
    /// function per table entry, and the `call_method`, `call_value`, and
    /// `class_has_method` entry points the program references (`pup_entry` reads
    /// `DISPATCH` itself).
    pub(super) fn dispatch(&self, emit: &Emit) -> String {
        let uses_method_call = emit.uses_method_call.get();
        let uses_call_value = emit.uses_call_value.get();
        let uses_attr_read = emit.uses_attr_read.get();
        let uses_pup_entry = emit.uses_pup_entry.get();
        let uses_engine = emit.uses_engine.get();
        let class_consts = self.class_const_tables(emit);
        if !(uses_method_call || uses_call_value || uses_attr_read || uses_pup_entry || uses_engine)
        {
            return class_consts;
        }
        let method_arms = self.method_arms(emit);
        let mut ids: Vec<u32> = emit.materialized.borrow().iter().copied().collect();
        ids.sort_unstable();
        let function_arms: String = ids
            .iter()
            .map(|&id| self.function_arm(id, &emit.analysis.registry[id as usize], emit))
            .collect();

        let mut out = dispatch_table(&ids, emit);
        if uses_method_call {
            out.push_str(
                "\nfn call_method(recv: Value, name: &str, args: impl Into<CallArgs>, env: &mut Env) -> DogeResult<Value> {\n",
            );
            out.push_str("    let member = member_value(&recv, name, &ClassConsts::NONE);\n    DISPATCH.call_member((recv, name), member, args.into(), env)\n}\n");
        }
        if uses_call_value {
            out.push_str(
                "\nfn call_value(callee: Value, args: impl Into<CallArgs>, env: &mut Env) -> DogeResult<Value> {\n",
            );
            out.push_str("    DISPATCH.call_value(callee, args.into(), env)\n}\n");
        }
        if uses_attr_read {
            out.push_str("\nfn class_has_method(class_id: u32, name: &str) -> bool {\n");
            out.push_str("    DISPATCH.has_method(class_id, name)\n}\n");
        }
        out.push_str(&class_consts);
        out.push_str(&method_arms);
        out.push_str(&function_arms);
        out
    }

    /// One arm per method a class defines, shared by every class that inherits
    /// it: bind the arguments, then call the method's wrapper on the receiver.
    fn method_arms(&self, emit: &Emit) -> String {
        let mut out = String::new();
        for class in &emit.index.classes {
            for (method, params) in &class.methods {
                out.push_str(&format!(
                    "\nfn {}(recv: Value, args: CallArgs, env: &mut Env) -> DogeResult<Value> {{\n",
                    method_arm(class.id, method)
                ));
                let label = format!("{}.{method}", class.name);
                let (bind, bound) = self.bind_args(&label, params, emit);
                out.push_str(&bind);
                let mut call_args = vec!["recv".to_string()];
                call_args.extend(bound);
                call_args.push("env".to_string());
                out.push_str(&format!(
                    "    {METHOD_PREFIX}{}_{method}({})\n}}\n",
                    class.id,
                    call_args.join(", ")
                ));
            }
        }
        out
    }

    /// The arm for `fn_id` `id`: bind the arguments, then call a user function's
    /// wrapper, a closure's wrapper with its captured cells first, or a
    /// constructor; a builtin or module function goes through `call_native`.
    fn function_arm(&self, id: u32, arm: &ArmSpec, emit: &Emit) -> String {
        let mut out = format!(
            "\nfn {FUNCTION_ARM_PREFIX}{id}(f: &FunctionData, args: CallArgs, env: &mut Env) -> DogeResult<Value> {{\n"
        );
        let (target, captures, label, params) = match arm {
            ArmSpec::TopFunc {
                file_id,
                name,
                params,
            } => (func_wrapper(*file_id, name), 0, name.as_str(), params),
            ArmSpec::Closure {
                name,
                id,
                params,
                captures,
            } => (
                format!("{CLOSURE_PREFIX}{id}"),
                *captures,
                name.as_str(),
                params,
            ),
            ArmSpec::Ctor { file_id, name } => {
                let class = emit
                    .index
                    .class_in(*file_id, name)
                    .expect("compiler bug: ctor arm for an unknown class");
                let params = emit.index.init_params(class);
                (
                    format!("{CTOR_PREFIX}{}", class.id),
                    0,
                    name.as_str(),
                    params,
                )
            }
            ArmSpec::Native {
                name,
                runtime_fn,
                signature,
            } => {
                let target = if *runtime_fn == crate::stdlib::PACK_ZOOM_RUNTIME_FN {
                    emit.uses_pup_entry.set(true);
                    format!("|a| natives::{runtime_fn}(pup_entry, &ZOOM, &zoom_globals(&*env), a)")
                } else if needs_engine(runtime_fn) {
                    format!("|a| natives::{runtime_fn}(a, &mut DISPATCH.engine(&mut *env))")
                } else {
                    format!("natives::{runtime_fn}")
                };
                out.push_str(&format!(
                    "    call_native(\"{}\", &{}, args, {target})\n}}\n",
                    escape_str(name),
                    signature_literal(signature)
                ));
                return out;
            }
        };
        let (bind, bound) = self.bind_args(label, params, emit);
        out.push_str(&bind);
        let mut call_args: Vec<String> = (0..captures)
            .map(|i| format!("f.captures[{i}].clone()"))
            .collect();
        call_args.extend(bound);
        call_args.push("env".to_string());
        out.push_str(&format!("    {target}({})\n}}\n", call_args.join(", ")));
        out
    }

    /// The statement that opens an arm: one `bind_args` call that binds the
    /// positional and keyword arguments, fills each unfilled optional parameter
    /// from its default, and packs the variadic, then destructures one value per
    /// binding slot. Returns it with the bound names.
    fn bind_args(&self, label: &str, params: &Params, emit: &Emit) -> (String, Vec<String>) {
        let bound: Vec<String> = (0..params.binding_names().len())
            .map(|i| format!("b{i}"))
            .collect();
        let defaults: Vec<String> = params
            .params
            .iter()
            .filter_map(|param| param.default.as_ref())
            .map(|default| format!("|| Ok({})", self.expr(default, emit)))
            .collect();
        let names: Vec<String> = params
            .params
            .iter()
            .map(|param| format!("\"{}\"", param.name))
            .collect();
        let bind = format!(
            "    let [{}] = bind_args(\"{}\", args, &[{}], &[{}], {})?;\n",
            bound.join(", "),
            escape_str(label),
            names.join(", "),
            defaults.join(", "),
            optional_str(params.vararg.as_deref()),
        );
        (bind, bound)
    }
}

/// `static DISPATCH`: per class id, every method an instance responds to, sorted
/// by name (an inherited one points at the ancestor's arm), then each class's
/// parent and constructor arm, then the function arms by id.
fn dispatch_table(ids: &[u32], emit: &Emit) -> String {
    let index = emit.index;
    let lineage: Vec<String> = index
        .classes
        .iter()
        .map(|class| {
            let parent = class
                .parent
                .map_or("None".to_string(), |id| format!("Some({id}u32)"));
            let ctor = emit.analysis.ctor_ids[&(class.file_id, class.name.clone())];
            format!("Lineage {{ parent: {parent}, ctor: {ctor}u32 }}")
        })
        .collect();
    let classes: Vec<String> = index
        .classes
        .iter()
        .map(|class| {
            let mut methods = index.effective_methods(class);
            methods.sort_unstable_by_key(|(method, _, _)| *method);
            let entries: Vec<String> = methods
                .into_iter()
                .map(|(method, def, _)| {
                    format!(
                        "Method::new(\"{}\", {})",
                        escape_str(method),
                        method_arm(def.id, method)
                    )
                })
                .collect();
            format!("&[{}]", entries.join(", "))
        })
        .collect();
    let functions: Vec<String> = ids
        .iter()
        .map(|id| format!("({id}u32, {FUNCTION_ARM_PREFIX}{id})"))
        .collect();
    format!(
        "\nstatic DISPATCH: Dispatch<Env> = Dispatch {{\n    classes: {},\n    lineage: {},\n    functions: {},\n}};\n",
        slice_literal(&classes),
        slice_literal(&lineage),
        slice_literal(&functions)
    )
}

/// Whether the builtin or stdlib member wired to `runtime_fn` takes the engine
/// running it.
fn needs_engine(runtime_fn: &str) -> bool {
    let builtin = crate::builtins::BUILTINS.iter().any(|b| {
        b.runtime_fn == runtime_fn && matches!(b.shape, BuiltinShape::Engine | BuiltinShape::Shows)
    });
    let member = crate::stdlib::MODULES
        .iter()
        .flat_map(|module| module.funcs)
        .any(|func| func.engine && func.runtime_fn == runtime_fn);
    builtin || member
}

/// The runtime `Signature` a native's arm binds its arguments to.
fn signature_literal(signature: &NativeSignature) -> String {
    let names: Vec<String> = signature
        .names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect();
    format!(
        "Signature {{ names: &[{}], required: {}, positional_only: {}, rest: {}, shape: {} }}",
        names.join(", "),
        signature.required,
        signature.positional_only,
        optional_str(signature.rest),
        optional_str(signature.hint.map(escape_str).as_deref()),
    )
}

/// `Some("name")` or `None`, as Rust.
fn optional_str(name: Option<&str>) -> String {
    name.map_or("None".to_string(), |name| format!("Some(\"{name}\")"))
}

/// A `&[…]` literal with one item per line, or `&[]` when there are none.
fn slice_literal(items: &[String]) -> String {
    if items.is_empty() {
        return "&[]".to_string();
    }
    let rows: String = items
        .iter()
        .map(|item| format!("        {item},\n"))
        .collect();
    format!("&[\n{rows}    ]")
}
