use super::*;

/// Every call reaching codegen passed the checker (`check/calls.rs`): its callee
/// resolves, and its arguments fit what that callee accepts. A broken invariant
/// here is a compiler bug, never a user error.
impl Codegen {
    pub(super) fn call(
        &self,
        callee: &Expr,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        emit: &Emit,
    ) -> String {
        match callee {
            Expr::Ident { name, .. } => {
                // A local shadows every other meaning: call through its value.
                if emit.locals.contains_key(name) {
                    positional_only(kwargs);
                    let callee_val = self.resolve_read(emit, name);
                    return self.indirect_call(&callee_val, args, emit);
                }
                if crate::builtins::is_builtin(name) {
                    positional_only(kwargs);
                    return self.builtin_call(name, args, emit);
                }
                if let Some(params) = emit.table().funcs.get(name) {
                    let (prelude, parts) = self.resolve_args(params, args, kwargs, emit);
                    let target = func_wrapper(emit.file_id, name);
                    return self.finish_call(emit, &prelude, parts, &target);
                }
                // `Shibe(...)`: a constructor, resolved statically.
                if let Some(class) = emit.class(name) {
                    return self.constructor_call(class, args, kwargs, emit);
                }
                if emit.module(name).is_some() || emit.user_module(name).is_some() {
                    unreachable!("compiler bug: the checker rejects calling a module");
                }
                // A top-level variable holding a function value: call it indirectly.
                positional_only(kwargs);
                let callee_val = format!("env.{}.clone()", field_name(emit.file_id, name));
                self.indirect_call(&callee_val, args, emit)
            }
            // `nerd.sqrt(16)` / `utils.square(6)`: a member call on a module.
            Expr::Attr { obj, name, .. }
                if matches!(obj.as_ref(), Expr::Ident { name: base, .. }
                    if emit.module(base).is_some() || emit.user_module(base).is_some()) =>
            {
                let Expr::Ident { name: base, .. } = obj.as_ref() else {
                    unreachable!("compiler bug: guarded to an Ident base")
                };
                if let Some(module) = emit.module(base) {
                    positional_only(kwargs);
                    self.module_call(module, name, args, emit)
                } else {
                    let fid = emit
                        .user_module(base)
                        .expect("compiler bug: module vanished");
                    self.user_module_call(fid, name, args, kwargs, emit)
                }
            }
            // `kabosu.speak(...)`: a method call, dispatched at runtime, so it takes
            // positional arguments only.
            Expr::Attr { obj, name, .. } => {
                positional_only(kwargs);
                emit.uses_method_call.set(true);
                let recv = self.expr(obj, emit);
                let call = format!(
                    "call_method({recv}, \"{}\", vec![{}], &mut *env)",
                    escape_str(name),
                    self.exprs(args, emit).join(", ")
                );
                self.fail(emit, call)
            }
            // Any other callee expression (`f()()`, `xs[0]()`) is called through
            // the value it evaluates to.
            _ => {
                positional_only(kwargs);
                let callee_val = self.expr(callee, emit);
                self.indirect_call(&callee_val, args, emit)
            }
        }
    }

    /// Each argument expression, emitted in order.
    fn exprs(&self, args: &[Expr], emit: &Emit) -> Vec<String> {
        args.iter().map(|arg| self.expr(arg, emit)).collect()
    }

    /// Call a value: dispatch through `call_value`, which routes a bound method
    /// back through `call_method` and everything else through `call_function`. The
    /// call is fallible and routed through [`Codegen::fail`].
    pub(super) fn indirect_call(&self, callee_val: &str, args: &[Expr], emit: &Emit) -> String {
        emit.uses_call_function.set(true);
        let call = format!(
            "call_value({callee_val}, vec![{}], &mut *env)",
            self.exprs(args, emit).join(", ")
        );
        self.fail(emit, call)
    }

    /// A constructor call `n_<id>(args…, &mut *env)` for `class`, resolving
    /// `args`/`kwargs` against its effective `init` header.
    pub(super) fn constructor_call(
        &self,
        class: &Class,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        emit: &Emit,
    ) -> String {
        let init_params = emit.index.init_params(class);
        let (prelude, parts) = self.resolve_args(init_params, args, kwargs, emit);
        let target = format!("{CTOR_PREFIX}{}", class.id);
        self.finish_call(emit, &prelude, parts, &target)
    }

    /// A stdlib member call `module.member(args)`: `{runtime_fn}(&a0, &a1, …)`
    /// through the fail suffix.
    pub(super) fn module_call(
        &self,
        module: &Module,
        member: &str,
        args: &[Expr],
        emit: &Emit,
    ) -> String {
        let func = module.func(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        let max_arity = func.max_arity();
        if args.len() < func.arity || args.len() > max_arity {
            unreachable!("compiler bug: the checker rejects a module call with the wrong arity");
        }
        // `pack.zoom(f, args)` also receives the generated pup trampoline and a
        // snapshot of the globals, so the pup can rebuild a fresh world and run the
        // call on its own thread. It calls values indirectly, so it needs the
        // function dispatcher too.
        if func.runtime_fn == crate::stdlib::PACK_ZOOM_RUNTIME_FN {
            emit.uses_call_function.set(true);
            emit.uses_pup_entry.set(true);
            let f = self.expr(&args[0], emit);
            let job = self.expr(&args[1], emit);
            let call = format!("pack_zoom(pup_entry, snapshot_env(&*env), &{f}, &{job})");
            return self.fail(emit, call);
        }
        let mut parts: Vec<String> = args
            .iter()
            .map(|arg| format!("&{}", self.expr(arg, emit)))
            .collect();
        // An omitted trailing optional argument reaches the runtime as `Value::None`.
        while parts.len() < max_arity {
            parts.push("&Value::None".to_string());
        }
        let call = format!("{}({})", func.runtime_fn, parts.join(", "));
        self.fail(emit, call)
    }

    /// A user module member call `utils.square(args)`: a constructor for one of
    /// the module's classes, or a direct call to its function's mangled wrapper.
    pub(super) fn user_module_call(
        &self,
        fid: u32,
        member: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        emit: &Emit,
    ) -> String {
        if let Some(class) = emit.index.class_in(fid, member) {
            return self.constructor_call(class, args, kwargs, emit);
        }
        let params = emit.index.file(fid).funcs.get(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        let (prelude, parts) = self.resolve_args(params, args, kwargs, emit);
        let target = func_wrapper(fid, member);
        self.finish_call(emit, &prelude, parts, &target)
    }

    /// `super.method(args)` inside a method body: resolve `method` statically to
    /// the nearest ancestor of the enclosing class that defines it, then call that
    /// ancestor's `mf_` wrapper with the current `self` as the receiver.
    pub(super) fn super_call(&self, method: &str, args: &[Expr], emit: &Emit) -> String {
        let class = emit
            .current_class
            .and_then(|id| emit.index.class(id))
            .expect("compiler bug: the checker rejects super outside a method");
        let parent = class
            .parent
            .and_then(|pid| emit.index.class(pid))
            .expect("compiler bug: the checker rejects super in a class without a parent");
        let (def, params) = emit
            .index
            .resolve_method(parent, method)
            .expect("compiler bug: the checker rejects super to a method no parent defines");
        let (prelude, mut parts) = self.resolve_args(params, args, &[], emit);
        parts.insert(0, self.resolve_read(emit, "self"));
        let target = format!("{METHOD_PREFIX}{}_{method}", def.id);
        self.finish_call(emit, &prelude, parts, &target)
    }

    pub(super) fn builtin_call(&self, name: &str, args: &[Expr], emit: &Emit) -> String {
        let builtin = crate::builtins::builtin(name)
            .expect("compiler bug: builtin_call on a name that is not a builtin");
        if !builtin.accepts(args.len()) {
            unreachable!("compiler bug: the checker rejects a builtin call with the wrong arity");
        }
        match builtin.shape {
            BuiltinShape::Fallible => {
                let arg = self.expr(&args[0], emit);
                self.fail(emit, format!("{}(&{arg})", builtin.runtime_fn))
            }
            BuiltinShape::Infallible => {
                let arg = self.expr(&args[0], emit);
                format!("{}(&{arg})", builtin.runtime_fn)
            }
            BuiltinShape::Range if args.len() == 1 => self.fail(
                emit,
                format!("range(&Value::int(0i64), &{})", self.expr(&args[0], emit)),
            ),
            BuiltinShape::Range => self.fail(
                emit,
                format!(
                    "range(&{}, &{})",
                    self.expr(&args[0], emit),
                    self.expr(&args[1], emit)
                ),
            ),
            BuiltinShape::Prompt if args.is_empty() => {
                self.fail(emit, format!("{}(None)", builtin.runtime_fn))
            }
            BuiltinShape::Prompt => self.fail(
                emit,
                format!(
                    "{}(Some(&{}))",
                    builtin.runtime_fn,
                    self.expr(&args[0], emit)
                ),
            ),
        }
    }

    /// Map a call's positional and keyword arguments onto a header's binding slots:
    /// fill each parameter from a positional argument, a keyword argument, or its
    /// default; collect any surplus positionals into the variadic. Returns a
    /// `let`-binding prelude (non-empty only when keyword arguments force an
    /// evaluation-order rewrite) and the argument expressions in binding order.
    pub(super) fn resolve_args(
        &self,
        params: &Params,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        emit: &Emit,
    ) -> (String, Vec<String>) {
        let n = params.params.len();
        let has_vararg = params.has_vararg();

        if !has_vararg && args.len() > n {
            unreachable!("compiler bug: the checker rejects surplus positional arguments");
        }

        if kwargs.is_empty() {
            let mut out = Vec::with_capacity(n + has_vararg as usize);
            for (i, param) in params.params.iter().enumerate() {
                match args.get(i) {
                    Some(arg) => out.push(self.expr(arg, emit)),
                    None => out.push(self.expr(required_default(param), emit)),
                }
            }
            if has_vararg {
                let extras = self.exprs(args.get(n..).unwrap_or_default(), emit);
                out.push(format!("Value::list(vec![{}])", extras.join(", ")));
            }
            return (String::new(), out);
        }

        // Keyword arguments present: evaluate every provided argument (positional
        // then keyword) into a temporary in written order, then arrange the
        // temporaries into binding order so evaluation stays left-to-right.
        let mut temps: Vec<String> = Vec::new();
        let mut slot: Vec<Option<usize>> = vec![None; n];
        let mut vararg_temps: Vec<usize> = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let ti = temps.len();
            temps.push(self.expr(arg, emit));
            if i < n {
                slot[i] = Some(ti);
            } else {
                vararg_temps.push(ti);
            }
        }
        for (kname, kexpr) in kwargs {
            let idx = params
                .params
                .iter()
                .position(|p| &p.name == kname)
                .expect("compiler bug: the checker rejects an unknown keyword argument");
            if slot[idx].is_some() {
                unreachable!("compiler bug: the checker rejects a repeated keyword argument");
            }
            let ti = temps.len();
            temps.push(self.expr(kexpr, emit));
            slot[idx] = Some(ti);
        }

        let mut out = Vec::with_capacity(n + has_vararg as usize);
        for (filled, param) in slot.iter().zip(&params.params) {
            match filled {
                Some(ti) => out.push(format!("__a{ti}")),
                None => out.push(self.expr(required_default(param), emit)),
            }
        }
        if has_vararg {
            let items: Vec<String> = vararg_temps.iter().map(|ti| format!("__a{ti}")).collect();
            out.push(format!("Value::list(vec![{}])", items.join(", ")));
        }

        let mut prelude = String::new();
        for (ti, expr) in temps.iter().enumerate() {
            prelude.push_str(&format!("let __a{ti} = {expr}; "));
        }
        (prelude, out)
    }

    /// Assemble a direct call from resolved argument expressions: append `env`,
    /// apply the fail suffix, and wrap in a block when a `let` prelude is present.
    pub(super) fn finish_call(
        &self,
        emit: &Emit,
        prelude: &str,
        mut parts: Vec<String>,
        target: &str,
    ) -> String {
        parts.push("&mut *env".to_string());
        let call = self.fail(emit, format!("{target}({})", parts.join(", ")));
        if prelude.is_empty() {
            call
        } else {
            format!("{{ {prelude}{call} }}")
        }
    }
}

/// The default that fills a parameter no argument reached.
fn required_default(param: &crate::ast::Param) -> &Expr {
    param
        .default
        .as_ref()
        .expect("compiler bug: the checker rejects a call missing a required argument")
}

/// Keyword arguments only reach a callee known at compile time; the checker
/// rejects them everywhere a call dispatches at runtime.
fn positional_only(kwargs: &[(String, Expr)]) {
    if !kwargs.is_empty() {
        unreachable!("compiler bug: the checker rejects keyword arguments on a runtime call");
    }
}
