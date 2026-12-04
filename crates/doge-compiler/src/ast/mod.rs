use num_bigint::BigInt;

use crate::token::Span;

mod analysis;
mod binding;
mod dump;
mod params;
#[cfg(test)]
mod tests;

pub(crate) use analysis::{child_exprs, contains_call, for_each_stmt_expr};
pub use analysis::{child_funcdefs, self_append, FuncDefRef};
pub use binding::{FrameLayout, Res};
pub use dump::dump;
pub use params::{BindError, BindPlan, Slot};

/// A whole parsed script: a sequence of top-level statements (the terminating
/// `wow` is consumed by the parser and not stored).
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    pub stmts: Vec<Stmt>,
}

/// One formal parameter in a function header: its name and, optionally, a
/// default value. A default is a literal (docs/SYNTAX.md §6), so it references no
/// names and is safe to evaluate fresh at every call site.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
    pub span: Span,
}

/// Positional parameters in order, plus an optional trailing variadic (`many rest`)
/// that collects the surplus arguments into a List. The parser enforces the order:
/// required, then defaulted, then the variadic.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Params {
    pub params: Vec<Param>,
    pub vararg: Option<String>,
}

/// Variants mirror the docs/GRAMMAR.md grammar.
// `ExprStmt` is the conventional name for a bare-expression statement.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// `such x = e`, or a destructuring `such a, b = e` / `such a, many rest = e`.
    /// `names` are the leading targets in order; `rest`, when present, is a
    /// trailing `many` collector that gathers the surplus into a List. A plain
    /// single declaration has one name and no `rest`.
    Decl {
        names: Vec<String>,
        rest: Option<String>,
        expr: Expr,
        span: Span,
        /// Where each name is written: `names` in order, then `rest`.
        name_spans: Vec<Span>,
        /// Where each name is bound, in the same order.
        slots: Vec<Res>,
    },
    /// `so X = e`
    ConstDecl {
        name: String,
        expr: Expr,
        span: Span,
        slot: Res,
    },
    /// `so math`, or the string-path form `so "lib/utils.doge"`. `module` is the
    /// binding name (the stem for a path import); `path` is the raw string of a
    /// path import, `None` for a bare-name import.
    Import {
        module: String,
        path: Option<String>,
        span: Span,
    },
    /// `[very] target = e`, or a destructuring `[very] a, b = e` /
    /// `[very] a, many rest = e`; `flavored` is true when written with `very`.
    /// `rest` is a trailing `many` collector that gathers the surplus into a List.
    /// `op` is `Some` for an augmented assignment (`target op= e`), which is
    /// single-target only: one `targets` entry, no `rest`.
    Assign {
        targets: Vec<Expr>,
        rest: Option<Expr>,
        expr: Expr,
        op: Option<BinOp>,
        flavored: bool,
        span: Span,
    },
    /// `bark e`
    Bark { expr: Expr, span: Span },
    /// `if / elif / else`. Each branch is (condition, body); `else_body` is the
    /// optional trailing `else` block.
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
        span: Span,
    },
    /// `for v in iter:`, or a destructuring `for k, v in iter:` /
    /// `for first, many rest in iter:`. `vars` are the leading loop variables in
    /// order; `rest`, when present, is a trailing `many` collector that gathers
    /// each element's surplus into a List. A plain loop has one var and no `rest`.
    For {
        vars: Vec<String>,
        rest: Option<String>,
        iter: Expr,
        body: Vec<Stmt>,
        span: Span,
        /// Where each loop variable is written: `vars` in order, then `rest`.
        var_spans: Vec<Span>,
        /// Where each loop variable is bound, in the same order.
        slots: Vec<Res>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    /// `such name much params: … wow`
    FuncDef {
        name: String,
        params: Params,
        body: Vec<Stmt>,
        span: Span,
        frame: Box<FrameLayout>,
    },
    /// `many Name [much Parent]: … wow`, a body of method definitions.
    ObjDef {
        name: String,
        parent: Option<String>,
        methods: Vec<Stmt>,
        span: Span,
    },
    /// `pls … oh no err! …`
    Try {
        body: Vec<Stmt>,
        err_name: String,
        handler: Vec<Stmt>,
        span: Span,
        err_span: Span,
        err_slot: Res,
    },
    /// `return [e]`
    Return { expr: Option<Expr>, span: Span },
    /// `bonk e`: raise a catchable error whose message is `e`'s display form.
    Bonk { expr: Expr, span: Span },
    /// `amaze cond [, message]`: a no-op when `cond` is truthy, else a catchable
    /// `AssertError` with `message`'s display form (or a default). The message is
    /// evaluated only on failure.
    Amaze {
        cond: Expr,
        message: Option<Expr>,
        span: Span,
    },
    /// `bork`
    Bork { span: Span },
    /// `continue`
    Continue { span: Span },
    /// A bare expression used as a statement, e.g. a call `greet(x)`.
    ExprStmt { expr: Expr },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int {
        /// Arbitrary precision, so a literal larger than `i64` survives to codegen.
        value: BigInt,
        span: Span,
    },
    Float {
        value: f64,
        span: Span,
    },
    Str {
        value: String,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    None {
        span: Span,
    },
    Ident {
        name: String,
        span: Span,
        res: Res,
    },
    List {
        items: Vec<Expr>,
        span: Span,
    },
    Dict {
        entries: Vec<(Expr, Expr)>,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    Unary {
        op: UnOp,
        operand: Box<Expr>,
        span: Span,
    },
    /// `f(a, b, key = c)`: keyword arguments are `(name, value)` pairs in source
    /// order, accepted only where the callee is known at compile time
    /// (docs/SYNTAX.md §6).
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        kwargs: Vec<(String, Expr)>,
        span: Span,
    },
    Index {
        obj: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    /// `obj[start:end:step]`; a `None` bound means that side's default.
    Slice {
        obj: Box<Expr>,
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        step: Option<Box<Expr>>,
        span: Span,
    },
    /// `then if cond else otherwise`; only the taken branch is evaluated.
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
        span: Span,
    },
    Attr {
        obj: Box<Expr>,
        name: String,
        span: Span,
    },
    /// `super.method(args)`: the parent's method, resolved statically. Only valid
    /// inside a method of a class that has a parent (docs/SYNTAX.md §8).
    SuperCall {
        method: String,
        args: Vec<Expr>,
        span: Span,
    },
    StrInterp {
        parts: Vec<InterpPart>,
        span: Span,
    },
}

/// One piece of a string-interpolation expression (`"a {b} c"`): literal text or
/// an embedded expression whose display form is spliced in at runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Rem,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    In,
    NotIn,
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::FloorDiv => "//",
            BinOp::Rem => "%",
            BinOp::Pow => "**",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Eq => "==",
            BinOp::NotEq => "!=",
            BinOp::Lt => "<",
            BinOp::LtEq => "<=",
            BinOp::Gt => ">",
            BinOp::GtEq => ">=",
            BinOp::In => "in",
            BinOp::NotIn => "not in",
            BinOp::And => "and",
            BinOp::Or => "or",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    BitNot,
}

impl UnOp {
    pub fn symbol(self) -> &'static str {
        match self {
            UnOp::Not => "not",
            UnOp::Neg => "neg",
            UnOp::BitNot => "~",
        }
    }
}

impl Stmt {
    /// The source span this statement starts at.
    pub fn span(&self) -> Span {
        match self {
            Stmt::Decl { span, .. }
            | Stmt::ConstDecl { span, .. }
            | Stmt::Import { span, .. }
            | Stmt::Assign { span, .. }
            | Stmt::Bark { span, .. }
            | Stmt::If { span, .. }
            | Stmt::For { span, .. }
            | Stmt::While { span, .. }
            | Stmt::FuncDef { span, .. }
            | Stmt::ObjDef { span, .. }
            | Stmt::Try { span, .. }
            | Stmt::Return { span, .. }
            | Stmt::Bonk { span, .. }
            | Stmt::Amaze { span, .. }
            | Stmt::Bork { span }
            | Stmt::Continue { span } => *span,
            Stmt::ExprStmt { expr } => expr.span(),
        }
    }

    /// The range a runtime failure of the statement itself underlines in both engines: from its
    /// start through its value or a `for`'s header (an unpacking failure), else just its start.
    pub fn error_span(&self) -> Span {
        match self {
            Stmt::Decl { span, expr, .. }
            | Stmt::ConstDecl { span, expr, .. }
            | Stmt::Assign { span, expr, .. }
            | Stmt::Bark { span, expr }
            | Stmt::Bonk { span, expr }
            | Stmt::For {
                span, iter: expr, ..
            } => span.to(expr.span()),
            Stmt::Amaze {
                span,
                cond,
                message,
            } => span.to(message.as_ref().unwrap_or(cond).span()),
            other => other.span(),
        }
    }
}

impl Expr {
    /// The source span this expression starts at.
    pub fn span(&self) -> Span {
        match self {
            Expr::Int { span, .. }
            | Expr::Float { span, .. }
            | Expr::Str { span, .. }
            | Expr::Bool { span, .. }
            | Expr::None { span }
            | Expr::Ident { span, .. }
            | Expr::List { span, .. }
            | Expr::Dict { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Index { span, .. }
            | Expr::Slice { span, .. }
            | Expr::Ternary { span, .. }
            | Expr::Attr { span, .. }
            | Expr::SuperCall { span, .. }
            | Expr::StrInterp { span, .. } => *span,
        }
    }
}

/// Call `f` with each statement block a statement contributes to its *enclosing*
/// scope: an `if`'s branch and `else` bodies, a `for`/`while` body, and a
/// `pls`/`oh no` body and handler. A nested function's or object's body is not
/// visited: it is its own scope. The match has no wildcard so a new
/// block-carrying statement cannot be silently skipped by capture analysis.
pub fn for_each_child_block<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a [Stmt])) {
    match stmt {
        Stmt::If {
            branches,
            else_body,
            ..
        } => {
            for (_, body) in branches {
                f(body);
            }
            if let Some(body) = else_body {
                f(body);
            }
        }
        Stmt::For { body, .. } | Stmt::While { body, .. } => f(body),
        Stmt::Try { body, handler, .. } => {
            f(body);
            f(handler);
        }
        Stmt::Decl { .. }
        | Stmt::ConstDecl { .. }
        | Stmt::Import { .. }
        | Stmt::Assign { .. }
        | Stmt::Bark { .. }
        | Stmt::FuncDef { .. }
        | Stmt::ObjDef { .. }
        | Stmt::Return { .. }
        | Stmt::Bonk { .. }
        | Stmt::Amaze { .. }
        | Stmt::Bork { .. }
        | Stmt::Continue { .. }
        | Stmt::ExprStmt { .. } => {}
    }
}

/// Every bound name in one scope (`such`/`so` declarations, `for` loop
/// variables, `oh no` error names, nested function definitions) in first-seen
/// order, each once. These become the scope's `Env` fields or hoisted locals.
/// A nested function's own body is not descended into.
pub fn hoisted_names(stmts: &[Stmt]) -> Vec<String> {
    let mut names = Vec::new();
    collect_hoisted(stmts, &mut names);
    names
}

/// The top-level hoisted names for `Env` fields: like [`hoisted_names`] but a
/// direct top-level `such name:` / `many Name:` is a static definition, not an
/// `Env` field, so those direct definitions are skipped (a function nested inside
/// a top-level `if`/`for` block is still a closure and does get a field).
pub(crate) fn toplevel_hoisted(stmts: &[Stmt]) -> Vec<String> {
    let mut names = Vec::new();
    for stmt in stmts {
        if matches!(stmt, Stmt::FuncDef { .. } | Stmt::ObjDef { .. }) {
            continue;
        }
        collect_hoisted(std::slice::from_ref(stmt), &mut names);
    }
    names
}

pub(crate) fn collect_hoisted(stmts: &[Stmt], names: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            // A nested function binds its name in this scope; its body is its own.
            Stmt::ConstDecl { name, .. } | Stmt::FuncDef { name, .. } => push_unique(names, name),
            Stmt::Decl {
                names: decl_names,
                rest,
                ..
            } => {
                for name in decl_names {
                    push_unique(names, name);
                }
                if let Some(rest) = rest {
                    push_unique(names, rest);
                }
            }
            Stmt::For { vars, rest, .. } => {
                for var in vars {
                    push_unique(names, var);
                }
                if let Some(rest) = rest {
                    push_unique(names, rest);
                }
            }
            Stmt::Try { err_name, .. } => push_unique(names, err_name),
            _ => {}
        }
        for_each_child_block(stmt, &mut |body| collect_hoisted(body, names));
    }
}

/// The variable names one statement binds itself, each with where it is
/// written: not its blocks' bindings, and not a function, object, or import.
pub(crate) fn stmt_bindings(stmt: &Stmt) -> Vec<(&str, Span)> {
    match stmt {
        Stmt::ConstDecl { name, span, .. } => vec![(name, *span)],
        Stmt::Decl {
            names,
            rest,
            name_spans,
            ..
        } => names
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(name_spans.iter().copied())
            .collect(),
        Stmt::For {
            vars,
            rest,
            var_spans,
            ..
        } => vars
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(var_spans.iter().copied())
            .collect(),
        Stmt::Try {
            err_name, err_span, ..
        } => vec![(err_name, *err_span)],
        _ => Vec::new(),
    }
}

pub(crate) fn push_unique(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|n| n == name) {
        names.push(name.to_string());
    }
}
