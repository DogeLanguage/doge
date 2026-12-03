use super::*;

/// The names one binding statement writes: `names` in order, then the `rest`
/// collector that takes the surplus as a List.
#[derive(Clone, Copy)]
pub(super) struct Names<'a> {
    names: &'a [String],
    rest: Option<&'a String>,
}

impl<'a> Names<'a> {
    pub(super) fn new(names: &'a [String], rest: &'a Option<String>) -> Self {
        Names {
            names,
            rest: rest.as_ref(),
        }
    }

    pub(super) fn one(name: &'a String) -> Self {
        Names {
            names: std::slice::from_ref(name),
            rest: None,
        }
    }
}

/// The item or field an augmented assignment writes back to, carrying the
/// already-emitted receiver (and index) expressions.
enum AugTarget<'a> {
    Index { recv: &'a str, idx: &'a str },
    Attr { recv: &'a str, field: &'a str },
}

impl Codegen {
    /// Bind the Rust expression `value` to `names`: directly for a single name,
    /// otherwise by unpacking it across them.
    pub(super) fn bind_names(
        &self,
        names: Names,
        value: &str,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        if let ([name], None) = (names.names, names.rest) {
            out.push_str(&format!("{pad}{}\n", self.emit_bind(emit, name, value)));
            return;
        }
        let n = self.emit_unpack(
            emit,
            level,
            value,
            names.names.len(),
            names.rest.is_some(),
            out,
        );
        for (i, name) in names.names.iter().chain(names.rest).enumerate() {
            let slot = format!("vals{n}[{i}].clone()");
            out.push_str(&format!("{pad}{}\n", self.emit_bind(emit, name, &slot)));
        }
    }

    /// A plain assignment: one target, or a destructuring across several
    /// targets and an optional `rest` collector.
    pub(super) fn assign(
        &self,
        targets: &[Expr],
        rest: Option<&Expr>,
        expr: &Expr,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        if let ([target], None) = (targets, rest) {
            if let Some((name, tail)) = self_append(target, expr) {
                self.emit_append(emit, level, name, tail, out);
                return;
            }
        }
        let value = self.expr(expr, emit);
        if let ([target], None) = (targets, rest) {
            self.emit_store(emit, level, target, &value, out);
            return;
        }
        let n = self.emit_unpack(emit, level, &value, targets.len(), rest.is_some(), out);
        for (i, target) in targets.iter().chain(rest).enumerate() {
            let slot = format!("vals{n}[{i}].clone()");
            self.emit_store(emit, level, target, &slot, out);
        }
    }

    /// `target op= rhs`: read the current value, combine it with `rhs`, and
    /// store the result back.
    pub(super) fn aug_assign(
        &self,
        target: &Expr,
        op: BinOp,
        expr: &Expr,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        match target {
            Expr::Ident { name, .. } if op == BinOp::Add => {
                self.emit_append(emit, level, name, expr, out);
            }
            Expr::Ident { .. } => {
                let cur = self.operand(target, emit, contains_call(expr));
                let rhs = self.operand(expr, emit, false);
                let value = self.fail(emit, format!("{}({cur}, {rhs})", binop_call(op)));
                let Expr::Ident { name, .. } = target else {
                    unreachable!("compiler bug: matched an Ident target above")
                };
                out.push_str(&format!("{pad}{}\n", self.emit_bind(emit, name, &value)));
            }
            Expr::Index { obj, index, .. } => {
                let recv = self.expr(obj, emit);
                let idx = self.expr(index, emit);
                let aug = AugTarget::Index {
                    recv: &recv,
                    idx: &idx,
                };
                let rhs = self.expr(expr, emit);
                self.emit_aug(emit, level, aug, op, &rhs, out);
            }
            Expr::Attr { obj, name, .. } => {
                let recv = self.expr(obj, emit);
                let field = escape_str(name);
                let aug = AugTarget::Attr {
                    recv: &recv,
                    field: &field,
                };
                let rhs = self.expr(expr, emit);
                self.emit_aug(emit, level, aug, op, &rhs, out);
            }
            _ => unreachable!("compiler bug: parser guarantees a valid assign target"),
        }
    }

    /// Store an already-computed value into a plain assignment target: a name,
    /// an item `xs[0]`, or a field `x.name`.
    fn emit_store(
        &self,
        emit: &mut Emit,
        level: usize,
        target: &Expr,
        value: &str,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        match target {
            Expr::Ident { name, .. } => {
                out.push_str(&format!("{pad}{}\n", self.emit_bind(emit, name, value)));
            }
            Expr::Index { obj, index, .. } => {
                let recv = self.expr(obj, emit);
                let idx = self.expr(index, emit);
                let call = format!("index_set(&{recv}, &{idx}, {value})");
                out.push_str(&format!("{pad}{};\n", self.fail(emit, call)));
            }
            Expr::Attr { obj, name, .. } => {
                let recv = self.expr(obj, emit);
                let field = escape_str(name);
                let call = format!("attr_set(&{recv}, \"{field}\", {value})");
                out.push_str(&format!("{pad}{};\n", self.fail(emit, call)));
            }
            _ => unreachable!("compiler bug: parser guarantees a valid assign target"),
        }
    }

    /// Emit the prologue of a destructuring bind: snapshot the right-hand value
    /// into `src{n}`, then split it into `vals{n}`: `fixed` elements, plus a
    /// trailing collector List when `rest` is set. A non-iterable value or a
    /// length mismatch fails through [`Codegen::fail`]. Returns `n`.
    fn emit_unpack(
        &self,
        emit: &mut Emit,
        level: usize,
        src: &str,
        fixed: usize,
        rest: bool,
        out: &mut String,
    ) -> u32 {
        let pad = "    ".repeat(level);
        let n = self.next_label(emit);
        out.push_str(&format!("{pad}let src{n} = {src};\n"));
        let call = format!("unpack_value(src{n}, {fixed}, {rest})");
        let vals = self.fail(emit, call);
        out.push_str(&format!("{pad}let vals{n} = {vals};\n"));
        n
    }

    /// `target op= rhs` for an item or field target: bind the receiver (and index)
    /// to temporaries so each is evaluated once, then read the current value,
    /// combine it with `rhs`, and store the result back.
    fn emit_aug(
        &self,
        emit: &mut Emit,
        level: usize,
        target: AugTarget,
        op: BinOp,
        rhs: &str,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let inner = "    ".repeat(level + 1);
        let n = self.next_label(emit);
        out.push_str(&format!("{pad}{{\n"));
        let (get, set) = match target {
            AugTarget::Index { recv, idx } => {
                out.push_str(&format!("{inner}let recv{n} = {recv};\n"));
                out.push_str(&format!("{inner}let idx{n} = {idx};\n"));
                (
                    format!("index_get(&recv{n}, &idx{n})"),
                    format!("index_set(&recv{n}, &idx{n}, new{n})"),
                )
            }
            AugTarget::Attr { recv, field } => {
                out.push_str(&format!("{inner}let recv{n} = {recv};\n"));
                (
                    format!("attr_get(&recv{n}, \"{field}\")"),
                    format!("attr_set(&recv{n}, \"{field}\", new{n})"),
                )
            }
        };
        let get = self.fail(emit, get);
        let combine = self.fail(emit, format!("{}(&cur{n}, &{rhs})", binop_call(op)));
        let set = self.fail(emit, set);
        out.push_str(&format!("{inner}let cur{n} = {get};\n"));
        out.push_str(&format!("{inner}let new{n} = {combine};\n"));
        out.push_str(&format!("{inner}{set};\n"));
        out.push_str(&format!("{pad}}}\n"));
    }

    /// `name += tail`, or `name = name + tail`: the value `name` held is read
    /// first, then `tail`, and `add_assign` appends in place when nothing else
    /// shares the value.
    fn emit_append(
        &self,
        emit: &mut Emit,
        level: usize,
        name: &str,
        tail: &Expr,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let n = self.next_label(emit);
        let old = self.resolve_read(emit, name);
        let tail = self.expr(tail, emit);
        let place = match emit.locals.get(name) {
            Some(Local::Cell) => format!("&mut {NAME_PREFIX}{name}.borrow_mut()"),
            Some(Local::Plain) => format!("&mut {NAME_PREFIX}{name}"),
            None => format!("&mut env.{}", field_name(emit.file_id, name)),
        };
        let call = self.fail(emit, format!("add_assign({place}, old{n}, &tail{n})"));
        out.push_str(&format!(
            "{pad}{{ let old{n} = {old}; let tail{n} = {tail}; {call}; }}\n"
        ));
    }

    /// A binding statement `name = value` (or the equivalent cell/env write). A
    /// `Cell` local is written through `cell_set`; a plain local or an `Env` field
    /// is a direct assignment.
    pub(super) fn emit_bind(&self, emit: &Emit, name: &str, value: &str) -> String {
        match emit.locals.get(name) {
            Some(Local::Cell) => format!("cell_set(&{NAME_PREFIX}{name}, {value});"),
            Some(Local::Plain) => format!("{NAME_PREFIX}{name} = {value};"),
            None => format!("env.{} = {value};", field_name(emit.file_id, name)),
        }
    }

    /// The Rust expression that reads a name currently in scope: a plain local
    /// clones, a `Cell` local reads through `cell_get`, and anything else is an
    /// `Env` field.
    pub(super) fn resolve_read(&self, emit: &Emit, name: &str) -> String {
        match emit.locals.get(name) {
            Some(Local::Cell) => format!("cell_get(&{NAME_PREFIX}{name})"),
            Some(Local::Plain) => format!("{NAME_PREFIX}{name}.clone()"),
            None => format!("env.{}.clone()", field_name(emit.file_id, name)),
        }
    }
}
