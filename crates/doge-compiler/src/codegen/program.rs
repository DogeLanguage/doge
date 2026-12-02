use super::*;

impl Codegen {
    /// The driver that assembles the whole Rust source: gather per-file analysis,
    /// then emit each section (run body, functions, objects, closures, source
    /// tables, `Env`/`main`, dispatchers) and concatenate them in a fixed order.
    pub(super) fn program(&self, program: &Program) -> Result<String, Diagnostic> {
        let index = ProgramIndex::build(program);
        let analysis = analyze_program(program);
        let env_fields = self.env_fields(program, &index);

        let mut emit = Emit {
            index: &index,
            file_id: 0,
            current_class: None,
            analysis: &analysis,
            uses_method_call: Cell::new(false),
            uses_call_function: Cell::new(false),
            uses_attr_read: Cell::new(false),
            uses_pup_entry: Cell::new(false),
            materialized: RefCell::new(HashSet::new()),
            locals: HashMap::new(),
            local_funcs: HashMap::new(),
            counter: 0,
            try_stack: Vec::new(),
            loop_stack: Vec::new(),
        };

        let run_body = self.emit_run_body(program, &mut emit)?;

        let mut funcs_src = String::new();
        self.emit_toplevel_funcs(program, &mut emit, &mut funcs_src)?;
        self.emit_objects(program, &mut emit, &mut funcs_src)?;
        self.emit_closures(&analysis, &mut emit, &mut funcs_src)?;

        // Dispatcher arms emit parameter defaults, which are self-contained
        // literals: clear any leftover try/loop context so a fallible default
        // (a dict literal) propagates with `?` rather than a stray break label.
        self.enter_file(&mut emit, 0);
        emit.try_stack.clear();
        emit.loop_stack.clear();
        // `call_value` and `call_method` reference each other (a bound method, a
        // `List.sort` key), so whenever either is needed both are emitted.
        let needs_dispatcher = emit.uses_method_call.get()
            || emit.uses_call_function.get()
            || !index.classes.is_empty();
        emit.uses_call_function.set(needs_dispatcher);
        let dispatcher = self.dispatcher(needs_dispatcher, &emit)?;
        let fn_dispatcher = self.function_dispatcher(&emit)?;
        let call_value = self.call_value_fn(&emit);
        let class_has_method = self.class_has_method_fn(&emit);
        let pup_support = self.emit_pup_support(&env_fields, &emit);

        let mut out = String::new();
        out.push_str("#![allow(warnings)]\n");
        out.push_str("#![forbid(unsafe_code)]\n");
        out.push_str("use doge_runtime::*;\n\n");
        self.emit_source_tables(&mut out);
        self.emit_env_and_main(&env_fields, &mut out);

        out.push_str("fn run(env: &mut Env) -> DogeResult<()> {\n");
        out.push_str(&run_body);
        out.push_str("    Ok(())\n");
        out.push_str("}\n");

        out.push_str(&funcs_src);
        out.push_str(&dispatcher);
        out.push_str(&fn_dispatcher);
        out.push_str(&call_value);
        out.push_str(&class_has_method);
        out.push_str(&pup_support);
        Ok(out)
    }

    /// The pup trampoline, emitted only when the program calls `pack.zoom`.
    /// `snapshot_env` packs every top-level binding (a `pack.zoom` argument's
    /// counterpart to the compiled `Env`) into a `Packed` snapshot, and `pup_entry`
    /// rebuilds a fresh `Env` from it on the pup's thread, unpacks the callee and
    /// its arguments, runs the call through `call_value`, and packs the result home.
    /// The two share one `env_fields` list, so their field order can never drift.
    fn emit_pup_support(&self, env_fields: &[String], emit: &Emit) -> String {
        if !emit.uses_pup_entry.get() {
            return String::new();
        }
        let mut out = String::new();

        out.push_str("\nfn snapshot_env(env: &Env) -> Packed {\n");
        out.push_str("    Packed::List(vec![\n");
        for field in env_fields {
            out.push_str(&format!("        pack_snapshot(&env.{field}),\n"));
        }
        out.push_str("    ])\n");
        out.push_str("}\n");

        out.push_str(
            "\nfn pup_entry(globals: Packed, f: Packed, args: Vec<Packed>) -> Result<Packed, PackedError> {\n",
        );
        out.push_str("    let mut globals = unpack_globals(globals).into_iter();\n");
        out.push_str("    let mut env = Env {\n");
        out.push_str("        cur_line: 0,\n");
        if self.multifile {
            out.push_str("        cur_file: 0,\n");
        }
        out.push_str("        depth: 0,\n");
        for field in env_fields {
            out.push_str(&format!(
                "        {field}: globals.next().unwrap_or(Value::None),\n"
            ));
        }
        out.push_str("    };\n");
        out.push_str("    let callee = unpack_packed(f);\n");
        out.push_str("    let args: Vec<Value> = args.into_iter().map(unpack_packed).collect();\n");
        out.push_str("    finish_pup(call_value(callee, args, &mut env))\n");
        out.push_str("}\n");
        out
    }

    /// The `Env` fields: the line tracker and recursion depth live in `main`, and
    /// this adds every file's top-level bound names — the entry's `v_` fields,
    /// then each module's `g_` constant fields. A direct top-level function/object
    /// is a static definition, not a field.
    fn env_fields(&self, program: &Program, index: &ProgramIndex) -> Vec<String> {
        let entry = &program.files[0];
        let mut env_fields: Vec<String> = toplevel_hoisted(&entry.script.stmts)
            .iter()
            .map(|name| field_name(0, name))
            .collect();
        for file in &program.files[1..] {
            let table = index.file(file.file_id);
            for name in &table.members {
                if table.consts.contains(name) {
                    env_fields.push(field_name(file.file_id, name));
                }
            }
        }
        env_fields
    }

    /// The body of `run`: first every module's constants in dependency order (so a
    /// module referencing another's constant sees it ready), then the entry's own
    /// top-level statements (skipping definitions and imports).
    fn emit_run_body(&self, program: &Program, emit: &mut Emit) -> Result<String, Diagnostic> {
        let mut run_body = String::new();
        for &fid in &program.init_order {
            self.enter_file(emit, fid);
            for stmt in &program.files[fid as usize].script.stmts {
                if matches!(stmt, Stmt::ConstDecl { .. }) {
                    self.stmt(stmt, 1, emit, &mut run_body)?;
                }
            }
        }
        self.enter_file(emit, 0);
        for stmt in &program.files[0].script.stmts {
            if matches!(
                stmt,
                Stmt::FuncDef { .. } | Stmt::ObjDef { .. } | Stmt::Import { .. }
            ) {
                continue;
            }
            self.stmt(stmt, 1, emit, &mut run_body)?;
        }
        Ok(run_body)
    }

    /// Every file's top-level functions, mangled by file id.
    fn emit_toplevel_funcs(
        &self,
        program: &Program,
        emit: &mut Emit,
        out: &mut String,
    ) -> Result<(), Diagnostic> {
        for file in &program.files {
            self.enter_file(emit, file.file_id);
            for stmt in &file.script.stmts {
                if let Stmt::FuncDef { span, .. } = stmt {
                    self.function(*span, emit, out)?;
                }
            }
        }
        Ok(())
    }

    /// Each object contributes a constructor plus a wrapper/body pair per method,
    /// mangled by its program-wide class id. Objects from every file are emitted;
    /// The index lists classes in file-then-source order, matching each file's
    /// `ObjDef` order.
    fn emit_objects(
        &self,
        program: &Program,
        emit: &mut Emit,
        out: &mut String,
    ) -> Result<(), Diagnostic> {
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
                self.constructor(index, class, out);
                emit.current_class = Some(class.id);
                for method in methods {
                    if let Stmt::FuncDef { span, .. } = method {
                        self.method(class, *span, emit, out)?;
                    }
                }
                emit.current_class = None;
            }
        }
        Ok(())
    }

    /// Every closure — nested functions, at any depth, in any file — emitted as a
    /// `c_`/`cb_` pair, ordered by id for stable output.
    fn emit_closures(
        &self,
        analysis: &Analysis,
        emit: &mut Emit,
        out: &mut String,
    ) -> Result<(), Diagnostic> {
        let mut closures: Vec<&FnInfo> = analysis
            .fn_info
            .values()
            .filter(|info| info.kind == FnKind::Closure)
            .collect();
        closures.sort_by_key(|info| info.fn_id);
        for info in closures {
            self.enter_file(emit, info.file_id);
            self.closure(info, emit, out)?;
        }
        Ok(())
    }
}
