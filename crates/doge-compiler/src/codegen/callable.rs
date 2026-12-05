use super::*;

/// One wrapper + body pair to emit: the two function names, the name a stack
/// frame shows, the value parameters, the body, and how its frame holds each
/// name (its captured cells lead the parameter list).
struct CallableSpec<'a> {
    wrapper_name: String,
    body_name: String,
    label: String,
    params: &'a [String],
    body: &'a [Stmt],
    frame: &'a FrameLayout,
    /// A closure's `fn_id`, for the body to reach the running function by its
    /// own name.
    closure: Option<u32>,
}

impl Codegen {
    /// Emit a top-level function as a wrapper + body pair, mangled by its file id.
    pub(super) fn function(&self, span: Span, emit: &mut Emit, out: &mut String) {
        let info = self.fn_info(emit, span);
        let spec = CallableSpec {
            wrapper_name: func_wrapper(emit.file_id, &info.name),
            body_name: func_body(emit.file_id, &info.name),
            label: info.name.clone(),
            params: &info.params,
            body: &info.body,
            frame: &info.frame,
            closure: None,
        };
        self.emit_callable(spec, emit, out)
    }

    /// Emit an object method as an `mf_`/`mb_` pair. A method is an ordinary
    /// callable whose first parameter is the implicit `self` receiver.
    pub(super) fn method(&self, class: &Class, span: Span, emit: &mut Emit, out: &mut String) {
        let info = self.fn_info(emit, span);
        emit.self_res = info.frame.params.first().copied().unwrap_or_default();
        let spec = CallableSpec {
            wrapper_name: format!("{METHOD_PREFIX}{}_{}", class.id, info.name),
            body_name: format!("{METHOD_BODY_PREFIX}{}_{}", class.id, info.name),
            label: format!("{}.{}", class.name, info.name),
            params: &info.params,
            body: &info.body,
            frame: &info.frame,
            closure: None,
        };
        self.emit_callable(spec, emit, out)
    }

    /// Emit a nested function as a `c_`/`cb_` pair, taking its captured cells as
    /// leading parameters.
    pub(super) fn closure(&self, info: &FnInfo, emit: &mut Emit, out: &mut String) {
        let id = info.fn_id.expect("compiler bug: closure without an id");
        let spec = CallableSpec {
            wrapper_name: format!("{CLOSURE_PREFIX}{id}"),
            body_name: format!("{CLOSURE_BODY_PREFIX}{id}"),
            label: info.name.clone(),
            params: &info.params,
            body: &info.body,
            frame: &info.frame,
            closure: Some(id),
        };
        self.emit_callable(spec, emit, out)
    }

    /// Emit a wrapper + body pair. The wrapper counts the call against the
    /// recursion limit and undoes it on every exit path, even a `?` inside the
    /// body, because `exit_call` runs after the body returns. Captured cells lead
    /// the parameter list; any local a nested closure captures becomes a `Cell`.
    fn emit_callable(&self, spec: CallableSpec, emit: &mut Emit, out: &mut String) {
        let CallableSpec {
            wrapper_name,
            body_name,
            label,
            params,
            body,
            frame,
            closure,
        } = spec;
        let captures: Vec<String> = frame
            .captures
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let captures = captures.as_slice();
        let wrapper_params = signature(captures, params, false);
        out.push_str(&format!(
            "\npub(crate) fn {wrapper_name}({wrapper_params}) -> DogeResult<Value> {{\n"
        ));
        out.push_str("    enter_call(&mut env.depth)?;\n");
        let call_args = {
            let mut v: Vec<String> = captures
                .iter()
                .chain(params.iter())
                .map(|p| format!("{NAME_PREFIX}{p}"))
                .collect();
            v.push("env".to_string());
            v.join(", ")
        };
        out.push_str(&format!("    let result = {body_name}({call_args});\n"));
        out.push_str("    exit_call(&mut env.depth);\n");
        out.push_str("    result\n");
        out.push_str("}\n");

        let body_params = signature(captures, params, true);
        out.push_str(&format!(
            "\npub(crate) fn {body_name}({body_params}) -> DogeResult<Value> {{\n"
        ));

        // A value parameter a nested closure captures is rebound to a fresh cell.
        for (param, res) in params.iter().zip(&frame.params) {
            if let Res::Cell(_) = res {
                out.push_str(&format!(
                    "    let {NAME_PREFIX}{param} = Rc::new(RefCell::new({NAME_PREFIX}{param}));\n"
                ));
            }
        }
        if let (Some(id), Res::Local(_) | Res::Cell(_)) = (closure, frame.itself) {
            let own: Vec<String> = captures
                .iter()
                .map(|c| format!("{NAME_PREFIX}{c}.clone()"))
                .collect();
            let value = format!(
                "Value::function({id}u32, \"{}\", vec![{}])",
                escape_str(&label),
                own.join(", ")
            );
            let value = match frame.itself {
                Res::Cell(_) => format!("new_cell({value})"),
                _ => value,
            };
            out.push_str(&format!("    let {NAME_PREFIX}{label} = {value};\n"));
        }
        for (name, res) in &frame.locals {
            match res {
                Res::Cell(_) => out.push_str(&format!(
                    "    let mut {NAME_PREFIX}{name}: Cell = new_cell(Value::None);\n"
                )),
                _ => out.push_str(&format!(
                    "    let mut {NAME_PREFIX}{name}: Value = Value::None;\n"
                )),
            }
        }

        emit.func_label = label;
        emit.try_stack.clear();
        emit.loop_stack.clear();
        emit.cleanup_stack.clear();
        for stmt in body {
            self.stmt(stmt, 1, emit, out);
        }
        out.push_str("    Ok(Value::None)\n");
        out.push_str("}\n");
    }

    /// Emit a constructor `n_<id>`: build a fresh instance tagged with this class,
    /// run the effective `init` (this class's, or the nearest ancestor's), and
    /// return the object. The callsite wraps the `n_` call in the fail suffix, so
    /// the `?` on `init` here is correct.
    pub(super) fn constructor(&self, index: &ProgramIndex, class: &Class, out: &mut String) {
        let init = index.effective_init(class);
        let init_binding = init
            .map(|(_, params)| params.binding_names())
            .unwrap_or_default();
        let ctor_params = signature(&[], &init_binding, false);
        out.push_str(&format!(
            "\npub(crate) fn {CTOR_PREFIX}{}({ctor_params}) -> DogeResult<Value> {{\n",
            class.id
        ));
        let object = match index.error_kind(class) {
            Some(kind) => format!(
                "error_object({}u32, \"{}\", ErrorKind::{})",
                class.id,
                escape_str(&class.name),
                kind.name
            ),
            None => format!(
                "Value::object({}u32, \"{}\")",
                class.id,
                escape_str(&class.name)
            ),
        };
        out.push_str(&format!("    let obj = {object};\n"));
        // `init` runs against the defining class's wrapper: an inherited `init`
        // dispatches to the ancestor's `mf_`, with the new object as the receiver.
        if let Some((def, _)) = init {
            let mut args: Vec<String> = vec!["obj.clone()".to_string()];
            args.extend(init_binding.iter().map(|p| format!("{NAME_PREFIX}{p}")));
            args.push("env".to_string());
            out.push_str(&format!(
                "    {METHOD_PREFIX}{}_init({})?;\n",
                def.id,
                args.join(", ")
            ));
        }
        out.push_str("    Ok(obj)\n");
        out.push_str("}\n");
    }
}
