use super::*;
use crate::ast::{CompClause, CompFor, CompKind};

impl Codegen {
    /// A call with a `many` spread among its arguments binds them when it runs:
    /// a method call dispatches by name, anything else is called through its value.
    pub(super) fn spread_call(
        &self,
        callee: &Expr,
        arguments: (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        if let Expr::Attr { obj, name, .. } = callee {
            if emit.import(obj).is_none() && self.class_ref(obj, emit).is_none() {
                return self.method_call(obj, name, arguments, span, emit);
            }
        }
        let callee_val = self.expr(callee, emit);
        self.value_call(&callee_val, &self.call_args(arguments, emit), span, emit)
    }

    /// `obj.name(args)` dispatched when it runs, on the value `obj` evaluates to.
    pub(super) fn method_call(
        &self,
        obj: &Expr,
        name: &str,
        arguments: (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        emit.uses_method_call.set(true);
        let target = if any_class_const(emit.index, name) {
            emit.uses_class_consts.set(true);
            emit.uses_member_call.set(true);
            "call_member"
        } else {
            "call_method"
        };
        let recv = self.expr(obj, emit);
        let call = format!(
            "{target}({recv}, \"{}\", {}, &mut *env)",
            escape_str(name),
            self.call_args(arguments, emit)
        );
        self.fail(emit, call, span)
    }

    /// The arguments of a call that binds when it runs, evaluated in written
    /// order: a `Vec<Value>` of the positional ones (each spread's List items in
    /// its place), as `CallArgs` with the keyword ones when there are any.
    pub(super) fn call_args(
        &self,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        emit: &Emit,
    ) -> String {
        let positional = if spreads(args) {
            self.spread_values(args, emit)
        } else {
            let parts = args.iter().map(|arg| self.expr(arg, emit)).collect();
            let written = args.iter().chain(kwargs.iter().map(|(_, value)| value));
            sequence(parts, later_may_fail(written))
        };
        if kwargs.is_empty() {
            return positional;
        }
        let keywords: Vec<String> = kwargs
            .iter()
            .map(|(name, value)| format!("(\"{}\", {})", escape_str(name), self.expr(value, emit)))
            .collect();
        format!(
            "CallArgs::keyed({positional}, vec![{}])",
            keywords.join(", ")
        )
    }

    /// The `Vec<Value>` of a call's arguments, each spread's List items in its
    /// place. A spread of anything but a List fails at the spread.
    pub(super) fn spread_values(&self, args: &[Expr], emit: &Emit) -> String {
        let mut out = format!("{{ let mut __args = Vec::with_capacity({}); ", args.len());
        for arg in args {
            match arg {
                Expr::Spread { expr, span } => {
                    let value = self.expr(expr, emit);
                    let spread = self.fail(
                        emit,
                        "spread_into(&mut __args, __spread)".to_string(),
                        *span,
                    );
                    out.push_str(&format!("let __spread = {value}; {spread}; "));
                }
                _ => out.push_str(&format!(
                    "let __arg = {}; __args.push(__arg); ",
                    self.expr(arg, emit)
                )),
            }
        }
        out.push_str("__args }");
        out
    }

    /// A closure's function value: its arm's id, and the cells it captures
    /// from here, in its frame's order.
    pub(super) fn closure_value(
        &self,
        (label, frame): (&str, &FrameLayout),
        span: Span,
        emit: &Emit,
    ) -> String {
        let id = emit
            .analysis
            .fn_info
            .get(&(emit.file_id, span))
            .and_then(|info| info.fn_id)
            .expect("compiler bug: a closure without an id");
        emit.materialized.borrow_mut().insert(id);
        let caps: Vec<String> = frame
            .captures
            .iter()
            .map(|(name, at)| self.captured_cell(name, *at, span, emit))
            .collect();
        format!(
            "Value::function({id}u32, \"{}\", vec![{}])",
            escape_str(label),
            caps.join(", ")
        )
    }

    /// The cell a closure or comprehension made at `span` captures for `name`:
    /// a cell of the frame here, or the global cell of a top-level loop.
    fn captured_cell(&self, name: &str, at: Res, span: Span, emit: &Emit) -> String {
        match at {
            Res::GlobalCell(_) => {
                let field = field_name(emit.file_id, name);
                let read = format!("global_cell(&env.{field}, \"{}\")", escape_str(name));
                self.fail(emit, read, span)
            }
            _ => format!("{NAME_PREFIX}{name}.clone()"),
        }
    }

    /// A comprehension as a Rust block: its first iterable is evaluated here,
    /// then the block declares the comprehension's own names, shadowing any of
    /// the same name around it, and runs one nested loop or `if` per clause.
    pub(super) fn comprehension(
        &self,
        (kind, clauses): (&CompKind, &[CompClause]),
        frame: &FrameLayout,
        span: Span,
        emit: &Emit,
    ) -> String {
        let Some((CompClause::For(first), rest)) = clauses.split_first() else {
            unreachable!("compiler bug: a comprehension starts with a for clause")
        };
        let inner = pad(1);
        let mut out = format!("{{\n{inner}let __walk = {};\n", self.walk(first, emit));
        for (name, at) in &frame.captures {
            if let Res::GlobalCell(_) = at {
                let cell = self.captured_cell(name, *at, span, emit);
                out.push_str(&format!("{inner}let {NAME_PREFIX}{name}: Cell = {cell};\n"));
            }
        }
        for (name, res) in &frame.locals {
            let (kind, value) = match res {
                Res::Cell(_) => ("Cell", "new_cell(Value::None)"),
                _ => ("Value", "Value::None"),
            };
            out.push_str(&format!(
                "{inner}let mut {NAME_PREFIX}{name}: {kind} = {value};\n"
            ));
        }
        let (start, finish) = match kind {
            CompKind::List(_) => ("Vec::new()", "Value::list(__gathered)"),
            CompKind::Set(_) => ("GatherSet::default()", "__gathered.finish()"),
            CompKind::Dict { .. } => ("GatherDict::default()", "__gathered.finish()"),
        };
        out.push_str(&format!("{inner}let mut __gathered = {start};\n"));
        out.push_str(&format!("{inner}for item in __walk {{\n"));
        self.bind_clause(first, 2, emit, &mut out);
        let mut level = 2;
        for clause in rest {
            let at = pad(level);
            match clause {
                CompClause::For(head) => {
                    let walk = self.walk(head, emit);
                    out.push_str(&format!("{at}for item in {walk} {{\n"));
                    self.bind_clause(head, level + 1, emit, &mut out);
                }
                CompClause::If(cond) => {
                    let cond = self.expr(cond, emit);
                    out.push_str(&format!("{at}if ({cond}).truthy() {{\n"));
                }
            }
            level += 1;
        }
        out.push_str(&self.gather(kind, level, emit));
        while level > 1 {
            level -= 1;
            out.push_str(&format!("{}}}\n", pad(level)));
        }
        out.push_str(&format!("{inner}{finish}\n}}"));
        out
    }

    /// The items a `for` clause's iterable walks, which fails at the iterable.
    fn walk(&self, head: &CompFor, emit: &Emit) -> String {
        let iter = self.expr(&head.iter, emit);
        self.fail(emit, format!("iter_value({iter})"), head.iter.span())
    }

    /// Bind the clause's variables to `item`, a new cell for each captured one,
    /// in lines at `level`.
    fn bind_clause(&self, head: &CompFor, level: usize, emit: &Emit, out: &mut String) {
        let names = Names::new(&head.vars, &head.rest, &head.slots, Bind::Fresh);
        self.bind_names(names, "item", head.span, level, emit, out);
    }

    /// The lines adding one item's element, or key and value, to what is
    /// gathered, at `level`.
    fn gather(&self, kind: &CompKind, level: usize, emit: &Emit) -> String {
        let pad = pad(level);
        match kind {
            CompKind::List(item) => {
                let value = self.expr(item, emit);
                format!("{pad}let __item = {value};\n{pad}__gathered.push(__item);\n")
            }
            CompKind::Set(item) => {
                let value = self.expr(item, emit);
                let add = self.fail(emit, "__gathered.add(__item)".to_string(), item.span());
                format!("{pad}let __item = {value};\n{pad}{add};\n")
            }
            CompKind::Dict { key, value } => {
                let k = self.expr(key, emit);
                let v = self.expr(value, emit);
                let add = self.fail(
                    emit,
                    "__gathered.add(__key, __value)".to_string(),
                    key.span(),
                );
                format!("{pad}let __key = {k};\n{pad}let __value = {v};\n{pad}{add};\n")
            }
        }
    }
}

/// The indentation of a generated line `level` deep.
fn pad(level: usize) -> String {
    "    ".repeat(level)
}

/// Whether a `many` spread passes some of a call's arguments.
pub(super) fn spreads(args: &[Expr]) -> bool {
    args.iter().any(|arg| matches!(arg, Expr::Spread { .. }))
}
