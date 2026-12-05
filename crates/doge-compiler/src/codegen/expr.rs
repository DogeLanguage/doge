use super::*;

impl Codegen {
    /// One expression node as a Rust expression string, its operands through
    /// [`Codegen::expr`]. Every fallible runtime call is routed through
    /// [`Codegen::fail`].
    pub(super) fn expr_node(&self, expr: &Expr, emit: &Emit) -> String {
        let span = expr.span();
        match expr {
            // A literal that fits an i64 emits the cheap `Value::int` fast path; one
            // larger than i64 is built once from its digit string.
            Expr::Int { value, .. } => match i64::try_from(value) {
                Ok(n) => format!("Value::int({n}i64)"),
                Err(_) => {
                    let at = emit.constants.borrow_mut().ints.intern(value.to_string());
                    format!("int_const({at})")
                }
            },
            Expr::Float { value, .. } => format!("Value::Float({value:?}f64)"),
            Expr::Str { value, .. } => str_const(value, emit),
            Expr::Bool { value, .. } => format!("Value::Bool({value})"),
            Expr::None { .. } => "Value::None".to_string(),
            Expr::Ident { name, res, .. } => match res {
                // A nested-function name is a `Cell` holding its function value,
                // so reading it yields that value with no special case.
                Res::Local(_) | Res::Cell(_) | Res::Global(_) | Res::GlobalCell(_) => {
                    self.resolve_read(emit, name, *res, span)
                }
                Res::Function(_) | Res::Builtin(_) => {
                    let id = match res {
                        Res::Builtin(at) => emit.analysis.builtin_ids[*at as usize],
                        _ => emit.analysis.top_func_ids[&(emit.file_id, name.clone())],
                    };
                    emit.materialized.borrow_mut().insert(id);
                    format!("Value::function({id}u32, \"{}\", vec![])", escape_str(name))
                }
                // A class name as a value: a callable that builds an instance,
                // materialized as a `Value::class` over its constructor arm.
                Res::Class => {
                    let class = emit
                        .class(name)
                        .expect("compiler bug: a name resolved to a class names one");
                    let id = emit.analysis.ctor_ids[&(class.file_id, name.clone())];
                    emit.materialized.borrow_mut().insert(id);
                    format!("Value::class({id}u32, \"{}\")", escape_str(name))
                }
                Res::Module | Res::Unresolved => {
                    unreachable!("compiler bug: the checker rejects {name} as a value")
                }
            },
            Expr::List { items, .. } => {
                let parts: Vec<String> = items.iter().map(|item| self.expr(item, emit)).collect();
                format!("Value::list({})", sequence(parts, later_may_fail(items)))
            }
            Expr::Set { items, .. } => {
                let parts: Vec<String> = items.iter().map(|item| self.expr(item, emit)).collect();
                let call = format!(
                    "Value::set_from_items({})",
                    sequence(parts, later_may_fail(items))
                );
                self.fail(emit, call, span)
            }
            Expr::Dict { entries, .. } => {
                let mut pairs = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    pairs.push(format!(
                        "({}, {})",
                        self.expr(key, emit),
                        self.expr(value, emit)
                    ));
                }
                let later = entries
                    .iter()
                    .skip(1)
                    .any(|(key, value)| may_fail(key) || may_fail(value));
                let call = format!("Value::dict_from_pairs({})", sequence(pairs, later));
                self.fail(emit, call, span)
            }
            Expr::Binary { op, lhs, rhs, .. } => self.binary(*op, lhs, rhs, span, emit),
            Expr::Unary { op, operand, .. } => {
                let inner = self.operand(operand, emit, false);
                let call = match op {
                    UnOp::Neg => format!("neg({inner})"),
                    UnOp::Not => format!("not_({inner})"),
                    UnOp::BitNot => format!("bitnot({inner})"),
                };
                self.fail(emit, call, span)
            }
            Expr::Index { obj, index, .. } => {
                let call = format!(
                    "index_get({}, {})",
                    self.operand(obj, emit, emit.takes_env(index)),
                    self.operand(index, emit, false)
                );
                self.fail(emit, call, span)
            }
            Expr::Slice {
                obj,
                start,
                end,
                step,
                ..
            } => {
                let parts = [start, end, step].map(Option::as_deref);
                let later_call =
                    |from: usize| parts[from..].iter().flatten().any(|e| emit.takes_env(e));
                let mut refs = vec![self.operand(obj, emit, later_call(0))];
                for (at, part) in parts.iter().enumerate() {
                    refs.push(match part {
                        Some(expr) => self.operand(expr, emit, later_call(at + 1)),
                        None => "&Value::None".to_string(),
                    });
                }
                self.fail(emit, format!("slice_get({})", refs.join(", ")), span)
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                // Only the taken branch is evaluated, so both arms live inside the
                // `if`, mirroring the short-circuit `and`/`or` shape in `binary`.
                let c = self.expr(cond, emit);
                let t = self.expr(then, emit);
                let e = self.expr(otherwise, emit);
                format!("{{ if ({c}).truthy() {{ {t} }} else {{ {e} }} }}")
            }
            Expr::Call {
                callee,
                args,
                kwargs,
                ..
            } => self.call(callee, (args, kwargs), span, emit),
            Expr::Attr { obj, name, .. } => {
                // `module.member` as a value: a const calls its runtime fn, a function
                // becomes a first-class function value.
                if let (Expr::Ident { name: base, .. }, Some(import)) =
                    (obj.as_ref(), emit.import(obj))
                {
                    if let Import::Stdlib(module) = import {
                        if let Some(const_fn) = module.const_fn(name) {
                            return format!("{const_fn}()");
                        }
                        let id = *emit
                            .analysis
                            .module_fn_ids
                            .get(&(base.clone(), name.clone()))
                            .expect("compiler bug: the checker rejects an unknown module member");
                        emit.materialized.borrow_mut().insert(id);
                        return format!("Value::function({id}u32, \"{base}.{name}\", vec![])");
                    }
                    if let Import::User(fid) = import {
                        if emit.index.class_in(fid, name).is_some() {
                            // `utils.Shibe` as a value: the module's constructor arm,
                            // sharing its id so it equals the module's own `Shibe`.
                            let id = emit.analysis.ctor_ids[&(fid, name.clone())];
                            emit.materialized.borrow_mut().insert(id);
                            return format!("Value::class({id}u32, \"{base}.{name}\")");
                        }
                        if emit.index.file(fid).consts.contains(name) {
                            let read = format!(
                                "global_get(&env.{}, \"{base}.{name}\")",
                                field_name(fid, name)
                            );
                            return self.fail(emit, read, span);
                        }
                        let id =
                            *emit.analysis.top_func_ids.get(&(fid, name.clone())).expect(
                                "compiler bug: the checker rejects an unknown module member",
                            );
                        emit.materialized.borrow_mut().insert(id);
                        return format!("Value::function({id}u32, \"{base}.{name}\", vec![])");
                    }
                }
                if let Some(class) = self.class_ref(obj, emit) {
                    return self.class_const_read(class, name, span, emit);
                }
                if any_class_const(emit.index, name) {
                    return self.member_read(obj, name, span, emit);
                }
                // A bare `obj.name` value read binds a method when there is no
                // field of that name (`such f = a.speak`); `class_has_method` is
                // the gate for object receivers, collections gate themselves.
                emit.uses_attr_read.set(true);
                let call = format!(
                    "attr_get_or_bind({}, \"{}\", &class_has_method)",
                    self.operand(obj, emit, false),
                    escape_str(name)
                );
                self.fail(emit, call, span)
            }
            Expr::SuperCall {
                method,
                args,
                kwargs,
                receiver,
                class,
                ..
            } => self.super_call(
                (method, class.as_deref(), *receiver),
                (args, kwargs),
                span,
                emit,
            ),
            Expr::StrInterp { parts, .. } => {
                let held = parts
                    .iter()
                    .filter(|part| matches!(part, InterpPart::Expr(..)))
                    .skip(1)
                    .any(part_may_fail);
                let mut prelude = String::new();
                let pieces: Vec<String> = parts
                    .iter()
                    .enumerate()
                    .map(|(at, part)| match part {
                        InterpPart::Lit(text) => str_const(text, emit),
                        InterpPart::Expr(hole, spec) => {
                            let piece = self.hole(hole, spec.as_ref(), emit);
                            if held {
                                prelude.push_str(&format!("let __h{at} = {piece}; "));
                                format!("__h{at}")
                            } else {
                                piece
                            }
                        }
                    })
                    .collect();
                let call = format!("interp(&[{}], {})", pieces.join(", "), emit.engine());
                let call = self.fail(emit, call, span);
                if held {
                    format!("{{ {prelude}{call} }}")
                } else {
                    call
                }
            }
            Expr::Lambda {
                params,
                body,
                span,
                frame,
            } => {
                let label = LambdaRef {
                    params,
                    body,
                    span: *span,
                    frame,
                }
                .label();
                self.closure_value((&label, frame), *span, emit)
            }
            Expr::Comprehension {
                kind,
                clauses,
                frame,
                ..
            } => self.comprehension((kind, clauses), frame, span, emit),
            Expr::Spread { .. } => {
                unreachable!("compiler bug: the parser makes a spread only as a call argument")
            }
        }
    }

    /// One interpolation hole's value: as it is, or formatted by its spec.
    fn hole(&self, hole: &Expr, spec: Option<&FormatSpec>, emit: &Emit) -> String {
        let Some(spec) = spec else {
            return self.expr(hole, emit);
        };
        let FormatSpec {
            fill,
            align,
            sign,
            zero,
            width,
            grouping,
            precision,
            kind,
            span,
        } = spec;
        let call = format!(
            "format_value({}, &FormatSpec {{ fill: {fill:?}, align: {align:?}, sign: {sign:?}, \
             zero: {zero}, width: {width:?}, grouping: {grouping:?}, precision: {precision:?}, \
             kind: {kind:?} }}, {})",
            self.operand(hole, emit, emit.hooks),
            emit.engine()
        );
        self.fail(emit, call, *span)
    }

    pub(super) fn binary(
        &self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
        emit: &Emit,
    ) -> String {
        // `and`/`or` are Rust block expressions with the right operand inside the
        // guard, so it is evaluated only when the left operand doesn't decide the
        // result. Both always yield a Bool (Doge rule, docs/SYNTAX.md §3).
        let short_circuit = match op {
            BinOp::And => Some(("!l.truthy()", false)),
            BinOp::Or => Some(("l.truthy()", true)),
            _ => None,
        };
        if let Some((decided, value)) = short_circuit {
            let l = self.expr(lhs, emit);
            let r = self.expr(rhs, emit);
            return format!(
                "{{ let l = {l}; if {decided} {{ Value::Bool({value}) }} else {{ Value::Bool(({r}).truthy()) }} }}"
            );
        }
        if matches!(op, BinOp::Eq | BinOp::NotEq | BinOp::In | BinOp::NotIn) {
            let l = self.operand(lhs, emit, emit.hooks || contains_call(rhs));
            let r = self.operand(rhs, emit, emit.hooks);
            let call = format!("{}({l}, {r}, {})", binop_call(op), emit.engine());
            return self.fail(emit, call, span);
        }
        let l = self.operand(lhs, emit, emit.takes_env(rhs));
        let r = self.operand(rhs, emit, false);
        self.fail(emit, format!("{}({l}, {r})", binop_call(op)), span)
    }

    /// A Rust `&Value` for an operator's operand. A variable is borrowed in place
    /// rather than cloned, except a captured cell (its borrow must not outlive the
    /// read) and a top-level variable when a later operand calls something (that
    /// call needs the whole `env`).
    pub(super) fn operand(&self, expr: &Expr, emit: &Emit, later_call: bool) -> String {
        match expr {
            Expr::Ident {
                name,
                res: res @ (Res::Local(_) | Res::Cell(_) | Res::Global(_) | Res::GlobalCell(_)),
                span,
            } => self.variable_operand(emit, (name, *res, *span), later_call),
            _ => format!("&{}", self.expr(expr, emit)),
        }
    }

    /// [`Codegen::operand`] for a variable the resolver bound to `res`.
    pub(super) fn variable_operand(
        &self,
        emit: &Emit,
        (name, res, span): (&str, Res, Span),
        later_call: bool,
    ) -> String {
        match res {
            Res::Local(_) => format!("&{NAME_PREFIX}{name}"),
            Res::Global(_) if !later_call => {
                let field = field_name(emit.file_id, name);
                let read = format!("global_ref(&env.{field}, \"{}\")", escape_str(name));
                self.fail(emit, read, span)
            }
            _ => format!("&{}", self.resolve_read(emit, name, res, span)),
        }
    }
}

/// A Str literal, shared from the constant pool rather than built again.
fn str_const(text: &str, emit: &Emit) -> String {
    let at = emit.constants.borrow_mut().strs.intern(text.to_string());
    format!("str_const({at})")
}
