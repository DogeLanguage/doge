//! Lambdas, comprehensions, and spreads: a function value made where it is
//! written, a List, Set, or Dict built in a frame of its own, and a List spread
//! into a call's arguments, as the compiled program makes and builds them.

use std::cell::RefCell;

use doge_compiler as dc;
use doge_runtime::{iter_value, DogeResult, GatherDict, GatherSet, Value, Walk};

use crate::names::Bind;
use crate::{cell, Ctx, Interp, Locals};

/// What a comprehension gathers, with the expressions each item adds.
enum Gathering<'e> {
    List(&'e dc::Expr, Vec<Value>),
    Set(&'e dc::Expr, GatherSet),
    Dict(&'e dc::Expr, &'e dc::Expr, GatherDict),
}

impl Interp {
    /// Evaluate one positional argument onto `args`: a `many` spread's List
    /// items, which fails at the spread for anything but a List, or the value.
    pub(crate) fn push_arg(
        &mut self,
        arg: &dc::Expr,
        args: &mut Vec<Value>,
        cx: Ctx,
    ) -> DogeResult<()> {
        match arg {
            dc::Expr::Spread { expr, span } => {
                let value = self.eval(expr, cx)?;
                self.at(doge_runtime::spread_into(args, value), cx, *span)
            }
            _ => {
                args.push(self.eval(arg, cx)?);
                Ok(())
            }
        }
    }

    /// The function value of the lambda at `span`, with the cells it captures.
    #[inline(never)]
    pub(crate) fn eval_lambda(&mut self, span: dc::Span, cx: Ctx) -> DogeResult<Value> {
        #[expect(
            clippy::expect_used,
            reason = "analysis registers every lambda of a file before any of it runs"
        )]
        let (id, label) = self
            .lambdas
            .get(&(cx.fid, span.start))
            .cloned()
            .expect("compiler bug: analysis registers every lambda before it runs");
        let made = self.function_value(id, &label, cx);
        self.at(made, cx, span)
    }

    /// The first clause's iterable is evaluated in `cx`; the rest runs in the
    /// comprehension's own frame.
    #[inline(never)]
    pub(crate) fn eval_comprehension(
        &mut self,
        (kind, clauses): (&dc::CompKind, &[dc::CompClause]),
        layout: &dc::FrameLayout,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        #[expect(
            clippy::unreachable,
            reason = "the parser starts every comprehension with a for clause"
        )]
        let Some((dc::CompClause::For(first), rest)) = clauses.split_first() else {
            unreachable!("compiler bug: a comprehension starts with a for clause")
        };
        let items = self.walk(first, cx)?;
        let captured = self.captured(layout, cx);
        let mut cells = self.at(captured, cx, span)?;
        cells.resize_with(layout.cells as usize, || cell(Value::None));
        let frame = Locals {
            values: RefCell::new(vec![Value::None; layout.values as usize]),
            cells: RefCell::new(cells),
        };
        let inner = Ctx {
            frame: &frame,
            ..cx
        };
        let mut gathering = match kind {
            dc::CompKind::List(item) => Gathering::List(item, Vec::new()),
            dc::CompKind::Set(item) => Gathering::Set(item, GatherSet::default()),
            dc::CompKind::Dict { key, value } => Gathering::Dict(key, value, GatherDict::default()),
        };
        for item in items {
            self.bind_clause(first, item, inner)?;
            self.clauses(rest, &mut gathering, inner)?;
        }
        Ok(match gathering {
            Gathering::List(_, items) => Value::list(items),
            Gathering::Set(_, set) => set.finish(),
            Gathering::Dict(_, _, dict) => dict.finish(),
        })
    }

    /// The items a `for` clause's iterable walks, which fails at the iterable.
    fn walk(&mut self, head: &dc::CompFor, cx: Ctx) -> DogeResult<Walk> {
        let iterable = self.eval(&head.iter, cx)?;
        self.at(iter_value(iterable), cx, head.iter.span())
    }

    /// Bind a `for` clause's variables to one item, a new cell for each
    /// captured one. An unpacking failure is located at the clause.
    fn bind_clause(&mut self, head: &dc::CompFor, item: Value, cx: Ctx) -> DogeResult<()> {
        self.at(doge_runtime::check_interrupt(), cx, head.span)?;
        let bound = self.bind_destructure((head.vars.len(), &head.slots), item, Bind::Fresh, cx);
        self.at(bound, cx, head.span)
    }

    /// The clauses after one item is bound, then what that item adds.
    fn clauses(
        &mut self,
        clauses: &[dc::CompClause],
        gathering: &mut Gathering,
        cx: Ctx,
    ) -> DogeResult<()> {
        match clauses.split_first() {
            None => self.gather(gathering, cx),
            Some((dc::CompClause::If(cond), rest)) => {
                if self.eval(cond, cx)?.truthy() {
                    self.clauses(rest, gathering, cx)?;
                }
                Ok(())
            }
            Some((dc::CompClause::For(head), rest)) => {
                for item in self.walk(head, cx)? {
                    self.bind_clause(head, item, cx)?;
                    self.clauses(rest, gathering, cx)?;
                }
                Ok(())
            }
        }
    }

    /// A Set's element or a Dict's key that is not a key type fails at itself.
    fn gather(&mut self, gathering: &mut Gathering, cx: Ctx) -> DogeResult<()> {
        match gathering {
            Gathering::List(item, items) => {
                items.push(self.eval(item, cx)?);
                Ok(())
            }
            Gathering::Set(item, set) => {
                let element = self.eval(item, cx)?;
                self.at(set.add(element), cx, item.span())
            }
            Gathering::Dict(key, value, dict) => {
                let k = self.eval(key, cx)?;
                let v = self.eval(value, cx)?;
                self.at(dict.add(k, v), cx, key.span())
            }
        }
    }
}
