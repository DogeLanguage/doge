use super::*;
use crate::ast::{CompClause, CompFor, CompKind};

impl Codegen {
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
        let mut out = format!("{{\nlet __walk = {};\n", self.walk(first, emit));
        for (name, at) in &frame.captures {
            if let Res::GlobalCell(_) = at {
                let cell = self.captured_cell(name, *at, span, emit);
                out.push_str(&format!("let {NAME_PREFIX}{name}: Cell = {cell};\n"));
            }
        }
        for (name, res) in &frame.locals {
            out.push_str(&match res {
                Res::Cell(_) => {
                    format!("let mut {NAME_PREFIX}{name}: Cell = new_cell(Value::None);\n")
                }
                _ => format!("let mut {NAME_PREFIX}{name}: Value = Value::None;\n"),
            });
        }
        let (start, finish) = match kind {
            CompKind::List(_) => ("Vec::new()", "Value::list(__gathered)"),
            CompKind::Set(_) => ("GatherSet::default()", "__gathered.finish()"),
            CompKind::Dict { .. } => ("GatherDict::default()", "__gathered.finish()"),
        };
        out.push_str(&format!("let mut __gathered = {start};\n"));
        out.push_str("for item in __walk {\n");
        self.bind_clause(first, emit, &mut out);
        let mut open = 1;
        for clause in rest {
            match clause {
                CompClause::For(head) => {
                    out.push_str(&format!("for item in {} {{\n", self.walk(head, emit)));
                    self.bind_clause(head, emit, &mut out);
                }
                CompClause::If(cond) => {
                    out.push_str(&format!("if ({}).truthy() {{\n", self.expr(cond, emit)));
                }
            }
            open += 1;
        }
        out.push_str(&self.gather(kind, emit));
        out.push_str(&"}\n".repeat(open));
        out.push_str(&format!("{finish}\n}}"));
        out
    }

    /// The items a `for` clause's iterable walks, which fails at the iterable.
    fn walk(&self, head: &CompFor, emit: &Emit) -> String {
        let iter = self.expr(&head.iter, emit);
        self.fail(emit, format!("iter_value({iter})"), head.iter.span())
    }

    /// Bind the clause's variables to `item`, a new cell for each captured one.
    fn bind_clause(&self, head: &CompFor, emit: &Emit, out: &mut String) {
        let names = Names::new(&head.vars, &head.rest, &head.slots, Bind::Fresh);
        self.bind_names(names, "item", head.span, 0, emit, out);
    }

    /// Add one item's element, or key and value, to what is gathered.
    fn gather(&self, kind: &CompKind, emit: &Emit) -> String {
        match kind {
            CompKind::List(item) => {
                format!(
                    "let __item = {};\n__gathered.push(__item);\n",
                    self.expr(item, emit)
                )
            }
            CompKind::Set(item) => {
                let value = self.expr(item, emit);
                let add = self.fail(emit, "__gathered.add(__item)".to_string(), item.span());
                format!("let __item = {value};\n{add};\n")
            }
            CompKind::Dict { key, value } => {
                let k = self.expr(key, emit);
                let v = self.expr(value, emit);
                let add = self.fail(
                    emit,
                    "__gathered.add(__key, __value)".to_string(),
                    key.span(),
                );
                format!("let __key = {k};\nlet __value = {v};\n{add};\n")
            }
        }
    }
}
