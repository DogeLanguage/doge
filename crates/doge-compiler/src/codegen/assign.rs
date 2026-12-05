use super::*;

/// The names one binding statement writes: `names` in order, then the `rest`
/// collector that takes the surplus as a List, with where each is bound.
#[derive(Clone, Copy)]
pub(super) struct Names<'a> {
    names: &'a [String],
    rest: Option<&'a String>,
    slots: &'a [Res],
    bind: Bind,
}

/// How a statement writes a name, which decides whether a shared cell is
/// written or replaced by a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Bind {
    /// `such`, `so`, or a nested function: a frame's cell is renewed per loop
    /// pass instead, while a global cell is new at each declaration.
    Declare,
    /// A loop variable or a caught error's name: a new cell every time.
    Fresh,
    /// A reassignment: into the current cell.
    Assign,
}

impl<'a> Names<'a> {
    pub(super) fn new(
        names: &'a [String],
        rest: &'a Option<String>,
        slots: &'a [Res],
        bind: Bind,
    ) -> Self {
        Names {
            names,
            rest: rest.as_ref(),
            slots,
            bind,
        }
    }

    pub(super) fn one(name: &'a String, slot: &'a Res) -> Self {
        Names {
            names: std::slice::from_ref(name),
            rest: None,
            slots: std::slice::from_ref(slot),
            bind: Bind::Declare,
        }
    }
}

/// An assignment target: a name, or the Rust expressions for an item's object
/// and index or a field's object.
enum Place<'t> {
    Name {
        name: &'t str,
        res: Res,
    },
    Item {
        recv: String,
        idx: String,
        at: Span,
    },
    Field {
        recv: String,
        field: String,
        at: Span,
    },
}

/// The item or field an augmented assignment writes back to, carrying the
/// already-emitted receiver (and index) expressions.
enum AugTarget<'a> {
    Index { recv: &'a str, idx: &'a str },
    Attr { recv: &'a str, field: &'a str },
}

impl Codegen {
    /// Bind the Rust expression `value` to `names`: directly for a single name,
    /// otherwise by unpacking it across them, an unpacking failure located at
    /// `whole`.
    pub(super) fn bind_names(
        &self,
        names: Names,
        value: &str,
        whole: Span,
        level: usize,
        emit: &Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        if let ([name], None, [res]) = (names.names, names.rest, names.slots) {
            out.push_str(&format!(
                "{pad}{}\n",
                self.emit_bind(emit, (name, *res, names.bind), value)
            ));
            return;
        }
        let shape = (names.names.len(), names.rest.is_some());
        let n = self.emit_unpack(emit, level, value, shape, whole, out);
        let bound = names.names.iter().chain(names.rest).zip(names.slots);
        for (i, (name, res)) in bound.enumerate() {
            let slot = format!("vals{n}[{i}].clone()");
            out.push_str(&format!(
                "{pad}{}\n",
                self.emit_bind(emit, (name, *res, names.bind), &slot)
            ));
        }
    }

    /// A plain assignment: one target, or a destructuring across several
    /// targets and an optional `rest` collector. `whole` is the statement. Every
    /// target's object and index evaluate first, left to right, then the right
    /// side, then the stores, left to right.
    pub(super) fn assign(
        &self,
        (targets, rest): (&[Expr], Option<&Expr>),
        expr: &Expr,
        whole: Span,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        if let ([target], None) = (targets, rest) {
            if let Some((name, tail)) = self_append(target, expr) {
                self.emit_append(emit, level, (name, target_res(target), tail), whole, out);
                return;
            }
            let place = self.place(emit, target);
            let value = self.expr(expr, emit);
            self.emit_store(emit, level, place, &value, out);
            return;
        }
        let places: Vec<Place> = targets
            .iter()
            .chain(rest)
            .map(|target| self.emit_place(emit, level, target, out))
            .collect();
        let value = self.expr(expr, emit);
        let shape = (targets.len(), rest.is_some());
        let n = self.emit_unpack(emit, level, &value, shape, whole, out);
        for (i, place) in places.into_iter().enumerate() {
            let slot = format!("vals{n}[{i}].clone()");
            self.emit_store(emit, level, place, &slot, out);
        }
    }

    /// What `target` writes to as Rust expressions: a name, an item's object and
    /// index, or a field's object. Rust evaluates a call's arguments left to
    /// right, so a single target's object and index still run before its value.
    fn place<'t>(&self, emit: &Emit, target: &'t Expr) -> Place<'t> {
        let at = target.span();
        match target {
            Expr::Ident { name, res, .. } => Place::Name { name, res: *res },
            Expr::Index { obj, index, .. } => Place::Item {
                recv: self.expr(obj, emit),
                idx: self.expr(index, emit),
                at,
            },
            Expr::Attr { obj, name, .. } => Place::Field {
                recv: self.expr(obj, emit),
                field: escape_str(name),
                at,
            },
            _ => unreachable!("compiler bug: parser guarantees a valid assign target"),
        }
    }

    /// [`Codegen::place`] with the object and index bound to temporaries first,
    /// for a destructuring whose value is computed after every target.
    fn emit_place<'t>(
        &self,
        emit: &mut Emit,
        level: usize,
        target: &'t Expr,
        out: &mut String,
    ) -> Place<'t> {
        let pad = "    ".repeat(level);
        let n = self.next_label(emit);
        match self.place(emit, target) {
            Place::Item { recv, idx, at } => {
                out.push_str(&format!("{pad}let recv{n} = {recv};\n"));
                out.push_str(&format!("{pad}let idx{n} = {idx};\n"));
                Place::Item {
                    recv: format!("recv{n}.clone()"),
                    idx: format!("idx{n}.clone()"),
                    at,
                }
            }
            Place::Field { recv, field, at } => {
                out.push_str(&format!("{pad}let recv{n} = {recv};\n"));
                Place::Field {
                    recv: format!("recv{n}.clone()"),
                    field,
                    at,
                }
            }
            name => name,
        }
    }

    /// `target op= rhs`: read the current value, combine it with `rhs`, and
    /// store the result back. Reading and storing fail at the target, the
    /// operator at the `whole` statement.
    pub(super) fn aug_assign(
        &self,
        target: &Expr,
        (op, expr): (BinOp, &Expr),
        whole: Span,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        match target {
            Expr::Ident { name, res, .. } if op == BinOp::Add => {
                self.emit_append(emit, level, (name, *res, expr), whole, out);
            }
            Expr::Ident { name, res, .. } => {
                let cur =
                    self.variable_operand(emit, (name, *res, target.span()), emit.takes_env(expr));
                let rhs = self.operand(expr, emit, false);
                let call = format!("{}({cur}, {rhs})", binop_call(op));
                let value = self.fail(emit, call, whole);
                out.push_str(&format!(
                    "{pad}{}\n",
                    self.emit_bind(emit, (name, *res, Bind::Assign), &value)
                ));
            }
            Expr::Index { obj, index, .. } => {
                let recv = self.expr(obj, emit);
                let idx = self.expr(index, emit);
                let aug = AugTarget::Index {
                    recv: &recv,
                    idx: &idx,
                };
                let rhs = self.expr(expr, emit);
                self.emit_aug(emit, level, aug, (op, &rhs), (target.span(), whole), out);
            }
            Expr::Attr { obj, name, .. } => {
                let recv = self.expr(obj, emit);
                let field = escape_str(name);
                let aug = AugTarget::Attr {
                    recv: &recv,
                    field: &field,
                };
                let rhs = self.expr(expr, emit);
                self.emit_aug(emit, level, aug, (op, &rhs), (target.span(), whole), out);
            }
            _ => unreachable!("compiler bug: parser guarantees a valid assign target"),
        }
    }

    /// Store an already-computed value into a place: a name, an item `xs[0]`,
    /// or a field `x.name`.
    fn emit_store(
        &self,
        emit: &mut Emit,
        level: usize,
        place: Place,
        value: &str,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let line = match place {
            Place::Name { name, res } => self.emit_bind(emit, (name, res, Bind::Assign), value),
            Place::Item { recv, idx, at } => {
                let call = format!("index_set(&{recv}, &{idx}, {value})");
                format!("{};", self.fail(emit, call, at))
            }
            Place::Field { recv, field, at } => {
                let call = if any_class_const(emit.index, &field) {
                    emit.uses_class_consts.set(true);
                    format!("attr_set_member(&{recv}, \"{field}\", {value}, &class_has_const)")
                } else {
                    format!("attr_set(&{recv}, \"{field}\", {value})")
                };
                format!("{};", self.fail(emit, call, at))
            }
        };
        out.push_str(&format!("{pad}{line}\n"));
    }

    /// Emit the prologue of a destructuring bind: snapshot the right-hand value
    /// into `src{n}`, then split it into `vals{n}`: `fixed` elements, plus a
    /// trailing collector List when `rest` is set. A non-iterable value or a
    /// length mismatch fails at `whole` through [`Codegen::fail`]. Returns `n`.
    fn emit_unpack(
        &self,
        emit: &Emit,
        level: usize,
        src: &str,
        (fixed, rest): (usize, bool),
        whole: Span,
        out: &mut String,
    ) -> u32 {
        let pad = "    ".repeat(level);
        let n = self.next_label(emit);
        out.push_str(&format!("{pad}let src{n} = {src};\n"));
        let call = format!("unpack_value(src{n}, {fixed}, {rest})");
        let vals = self.fail(emit, call, whole);
        out.push_str(&format!("{pad}let vals{n} = {vals};\n"));
        n
    }

    /// `target op= rhs` for an item or field target: bind the receiver (and index)
    /// to temporaries so each is evaluated once, then read the current value,
    /// combine it with `rhs`, and store the result back. The read and the store
    /// fail at `at`, the operator at `whole`.
    fn emit_aug(
        &self,
        emit: &mut Emit,
        level: usize,
        target: AugTarget,
        (op, rhs): (BinOp, &str),
        (at, whole): (Span, Span),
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
        let get = self.fail(emit, get, at);
        let engine = if takes_engine(op) {
            format!(", {}", emit.engine())
        } else {
            String::new()
        };
        let combine = format!("{}(&cur{n}, &{rhs}{engine})", binop_call(op));
        let combine = self.fail(emit, combine, whole);
        let set = self.fail(emit, set, at);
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
        (name, res, tail): (&str, Res, &Expr),
        whole: Span,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let n = self.next_label(emit);
        let old = self.resolve_read(emit, name, res, whole);
        let tail = self.expr(tail, emit);
        let field = field_name(emit.file_id, name);
        let place = match res {
            Res::Cell(_) => format!("&mut {NAME_PREFIX}{name}.borrow_mut()"),
            Res::Local(_) => format!("&mut {NAME_PREFIX}{name}"),
            Res::GlobalCell(_) => format!(
                "&mut env.{field}.get_or_insert_with(|| new_cell(Value::None)).borrow_mut()"
            ),
            _ => format!("env.{field}.get_or_insert(Value::None)"),
        };
        let shown = if emit.hooks {
            let call = format!("shown_operands(old{n}, tail{n}, {})", emit.engine());
            format!("let (old{n}, tail{n}) = {}; ", self.fail(emit, call, whole))
        } else {
            String::new()
        };
        let call = format!("add_assign({place}, old{n}, &tail{n})");
        let call = self.fail(emit, call, whole);
        out.push_str(&format!(
            "{pad}{{ let old{n} = {old}; let tail{n} = {tail}; {shown}{call}; }}\n"
        ));
    }

    /// A binding statement `name = value`, where the resolver put `name`: a
    /// local is assigned directly, a cell is written or replaced as `bind`
    /// says, and a global is an `Env` field, which is unset until a binding
    /// sets it.
    pub(super) fn emit_bind(
        &self,
        emit: &Emit,
        (name, res, bind): (&str, Res, Bind),
        value: &str,
    ) -> String {
        let field = field_name(emit.file_id, name);
        match (res, bind) {
            (Res::Cell(_), Bind::Fresh) => format!("{NAME_PREFIX}{name} = new_cell({value});"),
            (Res::Cell(_), _) => format!("cell_set(&{NAME_PREFIX}{name}, {value});"),
            (Res::Local(_), _) => format!("{NAME_PREFIX}{name} = {value};"),
            (Res::Global(_), _) => format!("env.{field} = Some({value});"),
            (Res::GlobalCell(_), Bind::Assign) => {
                format!("{{ let bound = {value}; global_cell_set(&mut env.{field}, bound); }}")
            }
            (Res::GlobalCell(_), _) => format!("env.{field} = Some(new_cell({value}));"),
            (other, _) => unreachable!("compiler bug: {name} binds as {other:?}, not a variable"),
        }
    }

    /// The Rust expression that reads variable `name`: a plain local clones, a
    /// `Cell` local reads through `cell_get`, and a global is an `Env` field,
    /// which fails at `span` while unset.
    pub(super) fn resolve_read(&self, emit: &Emit, name: &str, res: Res, span: Span) -> String {
        let field = field_name(emit.file_id, name);
        let shown = escape_str(name);
        match res {
            Res::Cell(_) => format!("cell_get(&{NAME_PREFIX}{name})"),
            Res::Local(_) => format!("{NAME_PREFIX}{name}.clone()"),
            Res::GlobalCell(_) => self.fail(
                emit,
                format!("global_cell_get(&env.{field}, \"{shown}\")"),
                span,
            ),
            _ => self.fail(emit, format!("global_get(&env.{field}, \"{shown}\")"), span),
        }
    }
}

/// Where an assignment's name target writes.
fn target_res(target: &Expr) -> Res {
    match target {
        Expr::Ident { res, .. } => *res,
        _ => Res::Unresolved,
    }
}
