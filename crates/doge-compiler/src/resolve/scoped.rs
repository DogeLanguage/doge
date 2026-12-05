//! Lambdas and comprehensions: expressions that resolve in a frame of their
//! own inside the code around them.

use super::frame::{Body, Frame};
use super::walk::{Flow, Walk};
use super::Block;
use crate::ast::{CompClause, CompKind, Expr, FrameLayout, Params};
use crate::token::Span;

impl Walk<'_> {
    /// Resolve a lambda in a frame of its own, which sees what is declared
    /// where it is written, like a nested function's.
    pub(super) fn lambda(&mut self, params: &Params, body: &mut Expr, span: Span) -> FrameLayout {
        let binding = params.binding_names();
        let frame = {
            let capture = |name: &str| self.capture(name, false);
            Frame::new(span, &binding, Body::Expr(body), &capture, None)
        };
        let mut declared = self.flow.declared.clone();
        declared.extend(binding.iter().cloned());
        let mut owners = self.flow.owners.clone();
        owners.push(span);
        self.declare_params(params, span);
        let flow = Flow {
            declared,
            in_function: true,
            owners,
        };
        self.inside(frame, flow, |walk| walk.expr(body))
    }

    /// Resolve a comprehension: its first iterable here, the rest in a frame of
    /// its own whose clauses declare their variables in order, gone after it.
    pub(super) fn comprehension(
        &mut self,
        kind: &mut CompKind,
        clauses: &mut [CompClause],
        span: Span,
    ) -> FrameLayout {
        if let Some(CompClause::For(head)) = clauses.first_mut() {
            self.expr(&mut head.iter);
        }
        let frame = {
            let capture = |name: &str| self.capture(name, false);
            Frame::new(
                span,
                &[],
                Body::Comprehension(kind, clauses),
                &capture,
                None,
            )
        };
        let flow = Flow {
            declared: self.flow.declared.clone(),
            in_function: self.flow.in_function,
            owners: self.flow.owners.clone(),
        };
        self.inside(frame, flow, |walk| {
            for (at, clause) in clauses.iter_mut().enumerate() {
                match clause {
                    CompClause::For(head) => {
                        if at > 0 {
                            walk.expr(&mut head.iter);
                        }
                        for (name, span) in head.names().zip(&head.var_spans) {
                            walk.record(name, *span, true, Some(Block::Comprehension));
                        }
                        head.slots = walk.bind(head.vars.iter().chain(head.rest.iter()));
                    }
                    CompClause::If(cond) => walk.expr(cond),
                }
            }
            match kind {
                CompKind::List(item) | CompKind::Set(item) => walk.expr(item),
                CompKind::Dict { key, value } => {
                    walk.expr(key);
                    walk.expr(value);
                }
            }
        })
    }
}
