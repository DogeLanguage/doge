use super::*;

impl Codegen {
    /// The driver that assembles the whole Rust source: gather per-file analysis,
    /// then emit each section (run body, functions, objects, closures, source
    /// tables, `Env`/`main`, dispatch) and concatenate them in a fixed order.
    /// Each function, object, and closure is a unit in a module of its own.
    pub(super) fn program(&self, program: &Program) -> String {
        let index = ProgramIndex::build(program);
        let analysis = analyze_program(program);
        let env_fields = self.env_fields(program);

        let mut emit = Emit {
            index: &index,
            file_id: 0,
            analysis: &analysis,
            uses_method_call: Cell::new(false),
            uses_call_value: Cell::new(false),
            uses_engine: Cell::new(false),
            hooks: index.classes.iter().any(|class| {
                let methods = class.methods.iter();
                methods
                    .map(|(name, _)| name)
                    .any(|name| name == "show" || name == "equals")
            }),
            uses_attr_read: Cell::new(false),
            uses_class_consts: Cell::new(false),
            uses_member_call: Cell::new(false),
            uses_builtin_classes: Cell::new(false),
            builtin_ctors: RefCell::new(HashSet::new()),
            uses_pup_entry: Cell::new(false),
            materialized: RefCell::new(HashSet::new()),
            counter: Cell::new(0),
            try_stack: Vec::new(),
            loop_stack: Vec::new(),
            cleanup_stack: Vec::new(),
            func_label: String::new(),
            sites: RefCell::new(Interned::default()),
            constants: RefCell::new(Constants::default()),
            site_mode: Cell::new(SiteMode::Own),
            chain_head: Cell::new(None),
        };

        let run_body = self.emit_run_body(program, &mut emit);

        let mut units = Vec::new();
        self.emit_toplevel_funcs(program, &mut emit, &mut units);
        self.emit_objects(program, &mut emit, &mut units);
        self.emit_closures(&analysis, &mut emit, &mut units);

        // Dispatch arms emit parameter defaults, which are self-contained
        // literals: clear any leftover try/loop context so a fallible default
        // (a dict literal) propagates with `?` rather than a stray break label.
        self.enter_file(&mut emit, 0);
        emit.try_stack.clear();
        emit.loop_stack.clear();
        emit.cleanup_stack.clear();
        emit.site_mode.set(SiteMode::Unsited);
        if emit.uses_builtin_classes.get() && emit.hooks {
            emit.uses_engine.set(true);
        }
        let dispatch = self.dispatch(&emit);
        let pup_support = self.emit_pup_support(program, &env_fields, &emit);
        if !dispatch.is_empty() || emit.uses_builtin_classes.get() {
            units.push(self.builtin_classes(&emit));
        }

        let mut out = String::new();
        out.push_str("#![allow(warnings)]\n");
        out.push_str("#![forbid(unsafe_code)]\n");
        out.push_str("use doge_runtime::*;\n\n");
        self.emit_source_tables(&emit.sites.borrow(), &mut out);
        let constants = emit.constants.borrow();
        emit_pool(
            &constants.strs,
            ["STRS", "STR_POOL", "str_const", "Value::str"],
            &mut out,
        );
        emit_pool(
            &constants.ints,
            ["INTS", "INT_POOL", "int_const", "Value::int_lit"],
            &mut out,
        );
        self.emit_env_and_main(&env_fields, &mut out);

        out.push_str("fn run(env: &mut Env) -> DogeResult<()> {\n");
        out.push_str(&run_body);
        out.push_str("    Ok(())\n");
        out.push_str("}\n");

        for (at, unit) in units.iter().enumerate() {
            emit_unit(at, unit, &mut out);
        }
        out.push_str(&dispatch);
        out.push_str(&pup_support);
        out
    }

    /// The pup trampoline, emitted only when the program calls `pack.zoom`.
    /// `zoom_globals` lists every top-level binding (the compiled `Env`) and `ZOOM`
    /// what each function and class names, so `pack.zoom` copies only what the
    /// pup's code can reach; `pup_entry` rebuilds a fresh `Env` from that copy on
    /// the pup's thread, unpacks the callee and its arguments, runs the call
    /// through `DISPATCH`, and packs the result home. They share one `env_fields`
    /// list, so their field order can never drift.
    fn emit_pup_support(&self, program: &Program, env_fields: &[EnvField], emit: &Emit) -> String {
        if !emit.uses_pup_entry.get() {
            return String::new();
        }
        let mut out = emit_zoom_table(program, emit.index, emit.analysis, env_fields);

        out.push_str(
            "\nfn pup_entry(globals: Vec<Option<Packed>>, f: Packed, args: Vec<Packed>) -> Result<Packed, PackedError> {\n",
        );
        out.push_str("    let mut globals = unpack_globals(globals).into_iter();\n");
        out.push_str("    let mut env = Env {\n");
        out.push_str("        depth: 0,\n");
        for field in env_fields {
            let value = if field.cell {
                "globals.next().flatten().map(new_cell)"
            } else {
                "globals.next().flatten()"
            };
            out.push_str(&format!("        {}: {value},\n", field.name));
        }
        out.push_str("    };\n");
        out.push_str("    let callee = unpack_packed(f);\n");
        out.push_str("    let args: Vec<Value> = args.into_iter().map(unpack_packed).collect();\n");
        out.push_str("    finish_pup(DISPATCH.call_value(callee, args.into(), &mut env))\n");
        out.push_str("}\n");
        out
    }

    /// The `Env` fields beyond the recursion depth: every file's global
    /// variables, the entry's as `v_` fields and each module's as `g<id>_`. A
    /// top-level function is a static definition, not a field.
    fn env_fields(&self, program: &Program) -> Vec<EnvField> {
        program
            .files
            .iter()
            .flat_map(|file| {
                file.names
                    .globals
                    .iter()
                    .filter(|global| !global.function)
                    .map(|global| EnvField {
                        name: field_name(file.file_id, &global.name),
                        shown: global.name.clone(),
                        cell: global.cell,
                    })
            })
            .collect()
    }

    /// The body of `run`: first every module's constants in dependency order (so a
    /// module referencing another's constant sees it ready), then the entry's own
    /// top-level statements (skipping definitions and imports).
    fn emit_run_body(&self, program: &Program, emit: &mut Emit) -> String {
        let mut run_body = String::new();
        for &fid in &program.init_order {
            self.enter_file(emit, fid);
            for stmt in &program.files[fid as usize].script.stmts {
                match stmt {
                    Stmt::ConstDecl { .. } => self.stmt(stmt, 1, emit, &mut run_body),
                    Stmt::ObjDef { .. } => self.class_consts(stmt, 1, emit, &mut run_body),
                    _ => {}
                }
            }
        }
        self.enter_file(emit, 0);
        for stmt in &program.files[0].script.stmts {
            match stmt {
                Stmt::FuncDef { .. } | Stmt::Import { .. } => continue,
                Stmt::ObjDef { .. } => {
                    self.class_consts(stmt, 1, emit, &mut run_body);
                    continue;
                }
                _ => {}
            }
            self.stmt(stmt, 1, emit, &mut run_body);
        }
        run_body
    }

    /// Every file's top-level functions, mangled by file id.
    fn emit_toplevel_funcs(&self, program: &Program, emit: &mut Emit, units: &mut Vec<String>) {
        for file in &program.files {
            self.enter_file(emit, file.file_id);
            for stmt in &file.script.stmts {
                if let Stmt::FuncDef { span, .. } = stmt {
                    let mut unit = String::new();
                    self.function(*span, emit, &mut unit);
                    units.push(unit);
                }
            }
        }
    }

    /// Each object contributes a constructor plus a wrapper/body pair per method,
    /// mangled by its program-wide class id. The index lists classes in
    /// file-then-source order, matching each file's `ObjDef` order.
    fn emit_objects(&self, program: &Program, emit: &mut Emit, units: &mut Vec<String>) {
        let index = emit.index;
        for file in &program.files {
            self.enter_file(emit, file.file_id);
            let file_classes = index.classes.iter().filter(|c| c.file_id == file.file_id);
            let objdefs = file
                .script
                .stmts
                .iter()
                .filter(|s| matches!(s, Stmt::ObjDef { .. }));
            for (class, stmt) in file_classes.zip(objdefs) {
                let Stmt::ObjDef { methods, .. } = stmt else {
                    unreachable!("compiler bug: class list and ObjDef filter disagree")
                };
                let mut unit = String::new();
                if index.error_kind(class).is_some() {
                    emit.uses_builtin_classes.set(true);
                }
                self.constructor(index, class, &mut unit);
                for method in methods {
                    if let Stmt::FuncDef { span, .. } = method {
                        self.method(class, *span, emit, &mut unit);
                    }
                }
                units.push(unit);
            }
        }
    }

    /// The wrapper of `Error.init`, which the runtime implements, and the
    /// constructor of each built-in error class the program calls or uses as a
    /// value.
    fn builtin_classes(&self, emit: &Emit) -> String {
        let mut unit = String::new();
        let materialized = emit.materialized.borrow();
        for class in emit.index.classes.iter().filter(|c| c.is_builtin()) {
            let ctor = emit.analysis.ctor_ids[&(class.file_id, class.name.clone())];
            if emit.builtin_ctors.borrow().contains(&class.id) || materialized.contains(&ctor) {
                self.constructor(emit.index, class, &mut unit);
            }
        }
        unit.push_str(&format!(
            "\npub(crate) fn {METHOD_PREFIX}{ERROR_CLASS}_init(recv: Value, message: Value, env: &mut Env) -> DogeResult<Value> {{\n    error_init(&recv, &message, {})\n}}\n",
            emit.engine()
        ));
        unit
    }

    /// Every closure (nested function, at any depth, in any file) emitted as a
    /// `c_`/`cb_` pair, ordered by id for stable output.
    fn emit_closures(&self, analysis: &Analysis, emit: &mut Emit, units: &mut Vec<String>) {
        let mut closures: Vec<&FnInfo> = analysis
            .fn_info
            .values()
            .filter(|info| info.kind == FnKind::Closure)
            .collect();
        closures.sort_by_key(|info| info.fn_id);
        for info in closures {
            self.enter_file(emit, info.file_id);
            let mut unit = String::new();
            self.closure(info, emit, &mut unit);
            units.push(unit);
        }
    }
}

/// One `Env` field: a global, unset (`None`) until a binding sets it, holding
/// a value or, for a global a top-level loop binds afresh, a cell.
pub(super) struct EnvField {
    pub(super) name: String,
    /// The global's name as a message shows it.
    pub(super) shown: String,
    pub(super) cell: bool,
}

/// One unit in a module of its own, which rustc can optimize on its own thread.
/// A unit reaches every other item through the crate root's imports.
fn emit_unit(at: usize, unit: &str, out: &mut String) {
    out.push_str(&format!("\nmod {UNIT_PREFIX}{at} {{\n    use super::*;\n"));
    for line in unit.lines() {
        if !line.is_empty() {
            out.push_str("    ");
            out.push_str(line);
        }
        out.push('\n');
    }
    out.push_str(&format!("}}\nuse {UNIT_PREFIX}{at}::*;\n"));
}

/// A constant pool: the literals' text in a static table, the values built from
/// it once per thread on first use, and the accessor every use site calls, which
/// shares a value instead of building it again.
fn emit_pool(pool: &Interned, [table, values, accessor, build]: [&str; 4], out: &mut String) {
    if pool.entries.is_empty() {
        return;
    }
    out.push_str(&format!(
        "static {table}: [&str; {}] = [\n",
        pool.entries.len()
    ));
    for entry in &pool.entries {
        out.push_str(&format!("    \"{}\",\n", escape_str(entry)));
    }
    out.push_str("];\n");
    out.push_str("thread_local! {\n");
    out.push_str(&format!(
        "    static {values}: Vec<Value> = {table}.iter().map(|text| {build}(text)).collect();\n"
    ));
    out.push_str("}\n");
    out.push_str(&format!(
        "fn {accessor}(at: usize) -> Value {{\n    {values}.with(|pool| pool[at].clone())\n}}\n\n"
    ));
}
