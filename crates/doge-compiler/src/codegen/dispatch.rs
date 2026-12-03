use super::*;

impl Codegen {
    /// Emit the single `call_method` dispatcher: one arm per (class, method),
    /// each binding its arguments at runtime before calling the method wrapper.
    /// A non-`Object` receiver (a List or Dict method, or a method on any other
    /// value) is forwarded to the runtime's `builtin_method`, with `call_value` as
    /// its way to call a function argument.
    /// Emitted only when the script defines an object or calls a method somewhere.
    pub(super) fn dispatcher(&self, uses_method_call: bool, emit: &Emit) -> String {
        let index = emit.index;
        if index.classes.is_empty() && !uses_method_call {
            return String::new();
        }
        let mut out = String::new();
        out.push_str(
            "\nfn call_method(recv: Value, name: &str, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {\n",
        );
        out.push_str(
            "    if !matches!(recv, Value::Object(_)) { return builtin_method(&recv, name, args, &mut |f, a| call_value(f, a, &mut *env)); }\n",
        );
        out.push_str("    match (object_class_id(&recv)?, name) {\n");
        for class in &index.classes {
            // Every method callable on this class — its own and every one inherited
            // — each dispatching to the ancestor `def` that actually defines it.
            for (method, def, params) in index.effective_methods(class) {
                out.push_str(&format!(
                    "        ({}u32, \"{}\") => {{\n",
                    class.id,
                    escape_str(method)
                ));
                let label = format!("{}.{method}", def.name);
                let (bind, bound) = self.bind_positional(&label, params, emit);
                out.push_str(&bind);
                let mut call_args = vec!["recv".to_string()];
                call_args.extend(bound);
                call_args.push("env".to_string());
                out.push_str(&format!(
                    "            {METHOD_PREFIX}{}_{method}({})\n",
                    def.id,
                    call_args.join(", ")
                ));
                out.push_str("        }\n");
            }
        }
        out.push_str("        _ => Err(no_such_method(&recv, name)),\n");
        out.push_str("    }\n");
        out.push_str("}\n");
        out
    }

    /// The `call_function` dispatcher: one arm per materialized `fn_id`, each
    /// checking arity before calling the target: a user function's
    /// recursion-guarded wrapper, or, through the runtime's `call_native`, a
    /// builtin/module function. Emitted only when the script calls something
    /// through a value.
    pub(super) fn function_dispatcher(&self, emit: &Emit) -> String {
        if !emit.uses_call_function.get() {
            return String::new();
        }
        let mut ids: Vec<u32> = emit.materialized.borrow().iter().copied().collect();
        ids.sort_unstable();

        let mut out = String::new();
        out.push_str(
            "\nfn call_function(f: &FunctionData, mut args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {\n",
        );
        out.push_str("    match f.fn_id {\n");
        for id in ids {
            let arm = &emit.analysis.registry[id as usize];
            out.push_str(&self.function_arm(id, arm, emit));
        }
        // Unreachable for any value the runtime built, since `callee_function`
        // rejects non-functions before dispatch — but keep it non-panicking.
        out.push_str(
            "        _ => Err(DogeError::type_error(\"very confuse. much function.\")),\n",
        );
        out.push_str("    }\n");
        out.push_str("}\n");
        out
    }

    /// The `call_value` shim every indirect call goes through: a bound method
    /// routes back through `call_method` (so it dispatches exactly like a direct
    /// `a.speak(...)`), and any other value unwraps to its `FunctionData` and goes
    /// through `call_function`. Emitted whenever the program calls a value.
    pub(super) fn call_value_fn(&self, emit: &Emit) -> String {
        if !emit.uses_call_function.get() {
            return String::new();
        }
        let mut out = String::new();
        out.push_str(
            "\nfn call_value(callee: Value, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {\n",
        );
        out.push_str("    if let Value::BoundMethod(m) = &callee {\n");
        out.push_str("        return call_method(m.receiver.clone(), &m.method, args, env);\n");
        out.push_str("    }\n");
        // `&*` derefs the `Rc<FunctionData>` explicitly: relying on deref coercion
        // through the `?` here trips rustc's expected-type propagation.
        out.push_str("    let f = callee_function(&callee)?;\n");
        out.push_str("    call_function(&*f, args, env)\n");
        out.push_str("}\n");
        out
    }

    /// The `class_has_method` gate a bound-method read consults: whether an
    /// instance of `class_id` responds to `name` (its own methods or an inherited
    /// one). One `(id, name)` pair per entry in every class's effective method set,
    /// matching the `call_method` dispatcher's arms. Emitted whenever the program
    /// reads a bare `obj.name` as a value; `false` when the program has no classes.
    pub(super) fn class_has_method_fn(&self, emit: &Emit) -> String {
        if !emit.uses_attr_read.get() {
            return String::new();
        }
        let mut pairs = Vec::new();
        let index = emit.index;
        for class in &index.classes {
            for (method, _, _) in index.effective_methods(class) {
                pairs.push(format!("({}u32, \"{}\")", class.id, escape_str(method)));
            }
        }
        let body = if pairs.is_empty() {
            "false".to_string()
        } else {
            format!("matches!((class_id, name), {})", pairs.join(" | "))
        };
        format!("\nfn class_has_method(class_id: u32, name: &str) -> bool {{ {body} }}\n")
    }

    /// One arm of the `call_function` dispatcher for a given `fn_id`.
    pub(super) fn function_arm(&self, id: u32, arm: &ArmSpec, emit: &Emit) -> String {
        let mut out = String::new();
        out.push_str(&format!("        {id}u32 => {{\n"));
        match arm {
            ArmSpec::TopFunc {
                file_id,
                name,
                params,
            } => {
                let (bind, mut call_args) = self.bind_positional(name, params, emit);
                out.push_str(&bind);
                call_args.push("&mut *env".into());
                out.push_str(&format!(
                    "            {}({})\n",
                    func_wrapper(*file_id, name),
                    call_args.join(", ")
                ));
            }
            ArmSpec::Closure {
                name,
                id,
                params,
                captures,
            } => {
                let (bind, bound) = self.bind_positional(name, params, emit);
                out.push_str(&bind);
                let mut call_args: Vec<String> = (0..*captures)
                    .map(|i| format!("f.captures[{i}].clone()"))
                    .collect();
                call_args.extend(bound);
                call_args.push("&mut *env".into());
                out.push_str(&format!(
                    "            {CLOSURE_PREFIX}{id}({})\n",
                    call_args.join(", ")
                ));
            }
            ArmSpec::Native {
                name,
                runtime_fn,
                arity: (min, max),
            } => {
                let target = if *runtime_fn == crate::stdlib::PACK_ZOOM_RUNTIME_FN {
                    emit.uses_pup_entry.set(true);
                    format!("|a| natives::{runtime_fn}(pup_entry, snapshot_env(&*env), a)")
                } else {
                    format!("natives::{runtime_fn}")
                };
                out.push_str(&format!(
                    "            call_native(\"{}\", {min}, {max}, &args, {target})\n",
                    escape_str(name)
                ));
            }
            ArmSpec::Ctor { file_id, name } => {
                let class = emit
                    .index
                    .class_in(*file_id, name)
                    .expect("compiler bug: ctor arm for an unknown class");
                let params = emit.index.init_params(class);
                let (bind, mut call_args) = self.bind_positional(name, params, emit);
                out.push_str(&bind);
                call_args.push("&mut *env".into());
                out.push_str(&format!(
                    "            {CTOR_PREFIX}{}({})\n",
                    class.id,
                    call_args.join(", ")
                ));
            }
        }
        out.push_str("        }\n");
        out
    }

    /// The statement that opens a user-function, method, or constructor arm: one
    /// `bind_positional` call that checks the count, fills each unfilled
    /// optional parameter from its default, and packs the variadic, then
    /// destructures one value per binding slot. Returns it with the bound names.
    fn bind_positional(&self, label: &str, params: &Params, emit: &Emit) -> (String, Vec<String>) {
        let bound: Vec<String> = (0..params.binding_names().len())
            .map(|i| format!("b{i}"))
            .collect();
        let defaults: Vec<String> = params
            .params
            .iter()
            .filter_map(|param| param.default.as_ref())
            .map(|default| format!("|| Ok({})", self.expr(default, emit)))
            .collect();
        let bind = format!(
            "            let [{}] = bind_positional(\"{}\", args, {}usize, &[{}], {})?;\n",
            bound.join(", "),
            escape_str(label),
            params.required(),
            defaults.join(", "),
            params.has_vararg(),
        );
        (bind, bound)
    }
}
