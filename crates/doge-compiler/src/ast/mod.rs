use num_bigint::BigInt;

use crate::token::Span;

mod analysis;
mod binding;
mod dump;
mod format;
mod ops;
mod params;
#[cfg(test)]
mod tests;

pub(crate) use analysis::{
    child_exprs, comprehension_exprs, comprehension_names, contains_call, for_each_stmt_expr,
    push_unique, stmt_bindings, toplevel_hoisted,
};
pub use analysis::{
    child_funcdefs, for_each_expr, hoisted_names, lambdas, self_append, top_level_uses, FuncDefRef,
    LambdaRef,
};
pub use binding::{FrameLayout, Res};
pub use dump::dump;
pub use format::FormatSpec;
pub(crate) use format::{DECIMAL_TYPES, FORMAT_TYPES};
pub use ops::{BinOp, UnOp};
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

/// The `oh no [err]!` clause of a `pls`.
#[derive(Debug, Clone, PartialEq)]
pub struct Catch {
    /// `None` for a bare `oh no!`, which binds nothing.
    pub name: Option<String>,
    /// The bound name, or the `oh no` of a bare catch.
    pub span: Span,
    pub slot: Res,
    pub body: Vec<Stmt>,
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
        /// The cells the body declares, renewed before each pass.
        fresh: Vec<(String, Res)>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        span: Span,
        /// The cells the body declares, renewed before each pass.
        fresh: Vec<(String, Res)>,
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
    /// `pls … [oh no [err]! …] [anyway …]`: at least one of the two clauses.
    Try {
        body: Vec<Stmt>,
        catch: Option<Catch>,
        /// The `anyway` block, run on every way out of `body` and the handler.
        cleanup: Option<Vec<Stmt>>,
        span: Span,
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
    /// `{a, b}`: braces with no `:`. An empty `{}` is a Dict.
    Set {
        items: Vec<Expr>,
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
    /// (docs/SYNTAX.md §6). A positional argument may be an [`Expr::Spread`].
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
        kwargs: Vec<(String, Expr)>,
        span: Span,
    },
    StrInterp {
        parts: Vec<InterpPart>,
        span: Span,
    },
    /// `much x, y: body`: a function value whose body is one expression. Like a
    /// nested function, it runs in a frame of its own that captures what it
    /// uses from around it.
    Lambda {
        params: Params,
        body: Box<Expr>,
        span: Span,
        frame: Box<FrameLayout>,
    },
    /// `[e for x in xs if c]`, `{k: v for …}`, `{e for …}`: a List, Dict, or Set
    /// built by one or more `for` clauses and their `if` filters. The first
    /// clause's iterable is evaluated around the comprehension; everything else
    /// runs in a frame of its own, which binds the clauses' variables afresh for
    /// each item.
    Comprehension {
        kind: CompKind,
        clauses: Vec<CompClause>,
        span: Span,
        frame: Box<FrameLayout>,
    },
    /// `many xs` as a call's positional argument: the List's items become
    /// arguments. The parser makes one nowhere else.
    Spread {
        expr: Box<Expr>,
        span: Span,
    },
}

/// What a comprehension builds, from the expressions it evaluates per item.
#[derive(Debug, Clone, PartialEq)]
pub enum CompKind {
    List(Box<Expr>),
    Set(Box<Expr>),
    Dict { key: Box<Expr>, value: Box<Expr> },
}

/// One clause of a comprehension, in source order: the first is always a `for`.
#[derive(Debug, Clone, PartialEq)]
pub enum CompClause {
    For(CompFor),
    If(Expr),
}

/// `for vars in iter` inside a comprehension, with the `for` statement's target
/// rules: leading names, then an optional `many rest` collector.
#[derive(Debug, Clone, PartialEq)]
pub struct CompFor {
    pub vars: Vec<String>,
    pub rest: Option<String>,
    pub iter: Expr,
    /// From `for` through the iterable: where an unpacking failure is located.
    pub span: Span,
    /// Where each variable is written: `vars` in order, then `rest`.
    pub var_spans: Vec<Span>,
    /// Where each variable is bound, in the same order.
    pub slots: Vec<Res>,
}

impl CompKind {
    /// The expressions evaluated for each item, in evaluation order.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            CompKind::List(item) | CompKind::Set(item) => vec![item],
            CompKind::Dict { key, value } => vec![key, value],
        }
    }
}

impl CompFor {
    /// Every name the clause binds, in order: `vars`, then `rest`.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.vars.iter().chain(&self.rest)
    }
}

/// One piece of a string-interpolation expression (`"a {b} c"`): literal text or
/// an embedded expression spliced in at runtime, in its display form or as its
/// format spec (`"{x:.2f}"`) says.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr, Option<FormatSpec>),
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
            | Expr::Set { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Index { span, .. }
            | Expr::Slice { span, .. }
            | Expr::Ternary { span, .. }
            | Expr::Attr { span, .. }
            | Expr::SuperCall { span, .. }
            | Expr::StrInterp { span, .. }
            | Expr::Lambda { span, .. }
            | Expr::Comprehension { span, .. }
            | Expr::Spread { span, .. } => *span,
        }
    }
}

/// Call `f` with each statement block a statement contributes to its *enclosing*
/// scope: an `if`'s branch and `else` bodies, a `for`/`while` body, and a
/// `pls` body, handler, and `anyway` block. A nested function's or object's body is not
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
        Stmt::Try {
            body,
            catch,
            cleanup,
            ..
        } => {
            f(body);
            if let Some(catch) = catch {
                f(&catch.body);
            }
            if let Some(cleanup) = cleanup {
                f(cleanup);
            }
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
