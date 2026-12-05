//! The generator's v0.4.0 constructs: the case's classes, keyword closures,
//! `anyway` cleanups, and raising its own error class.

use super::{Case, Ty, Var};

impl Case {
    /// `K_<seed>`: a constant, an `init` with a default, `show` and `equals`
    /// hooks, and a method with a keyword parameter; `S_<seed>`, its subclass,
    /// calling `super` from a lambda; and `E_<seed>`, an error class.
    pub(super) fn classes(&mut self) {
        let (class, sub, error) = (self.class("K"), self.class("S"), self.class("E"));
        let constant = self.int_literal();
        let fallback = self.int_literal();
        let step = self.rng.int_in(0, 3);
        let lines: [(usize, String); 29] = [
            (0, format!("many {class}:")),
            (1, format!("so C = {constant}")),
            (1, format!("such init much v = {fallback}:")),
            (2, "self.v = v".into()),
            (1, "wow".into()),
            (1, "such show:".into()),
            (2, format!("return \"{class}<{{self.v}}>\"")),
            (1, "wow".into()),
            (1, "such equals much o:".into()),
            (2, format!("return isa(o, {class}) and self.v == o.v")),
            (1, "wow".into()),
            (1, format!("such bump much by = {step}:")),
            (2, "return self.v + by + self.C".into()),
            (1, "wow".into()),
            (0, "wow".into()),
            (0, format!("many {sub} much {class}:")),
            (1, "such bump much by = 1:".into()),
            (2, "return (much x: super.bump(by = x))(by) * 2".into()),
            (1, "wow".into()),
            (1, "such show:".into()),
            (2, format!("return \"{sub}(\" + super.show() + \")\"")),
            (1, "wow".into()),
            (0, "wow".into()),
            (0, format!("many {error} much Error:")),
            (1, "such init much what, code = 0:".into()),
            (2, "super.init(\"{what}#{code}\")".into()),
            (2, "self.code = code".into()),
            (1, "wow".into()),
            (0, "wow".into()),
        ];
        for (indent, text) in lines {
            self.line(indent, &text);
        }
        self.classes = true;
    }

    pub(super) fn class(&self, prefix: &str) -> String {
        format!("{prefix}_{}", self.seed)
    }

    /// An instance of `K_<seed>` or `S_<seed>`, built positionally, by keyword,
    /// or with the default.
    pub(super) fn object(&mut self, depth: usize) -> String {
        let class = if self.rng.chance(50) {
            self.class("K")
        } else {
            self.class("S")
        };
        match self.rng.below(3) {
            0 => format!("{class}()"),
            1 => format!("{class}(v = {})", self.expr(Ty::Int, depth)),
            _ => format!("{class}({})", self.expr(Ty::Int, depth)),
        }
    }

    /// `pls`, an optional `oh no`, and an `anyway` whose cleanup prints, around a
    /// block that may `bork`, `continue`, `return`, or fail.
    pub(super) fn cleanup(&mut self, indent: usize, depth: usize) {
        self.line(indent, "pls");
        self.block(indent + 1, depth + 1);
        if self.rng.chance(50) {
            let err = self.name("e");
            self.line(indent, &format!("oh no {err}!"));
            self.line(indent + 1, &format!("bark \"caught {{{err}.type}}\""));
        }
        self.line(indent, "anyway");
        let shown = self.expr(Ty::Int, 1);
        self.line(indent + 1, &format!("bark \"cleanup {{{shown}}}\""));
    }

    /// Raises the case's own error class (or a built-in error) and catches it
    /// by its class.
    pub(super) fn raise_own(&mut self, indent: usize, depth: usize) {
        let (error, err) = (self.class("E"), self.name("e"));
        let what = self.expr(Ty::Str, 1);
        let raised = match self.rng.below(3) {
            0 => format!("{error}({what})"),
            1 => format!("{error}({what}, code = {})", self.expr(Ty::Int, 1)),
            _ => format!("ValueError({what})"),
        };
        self.line(indent, "pls");
        if self.rng.chance(50) {
            self.block(indent + 1, depth + 1);
        }
        let cond = self.expr(Ty::Bool, 1);
        self.line(indent + 1, &format!("if {cond}:"));
        self.line(indent + 2, &format!("bonk {raised}"));
        self.line(indent, &format!("oh no {err}!"));
        self.line(indent + 1, &format!("if isa({err}, {error}):"));
        self.line(
            indent + 2,
            &format!("bark [{err}.type, {err}.message, {err}.code, isa({err}, Error)]"),
        );
        self.line(indent + 1, "else:");
        self.line(indent + 2, &format!("bark [{err}.type, {err}.message]"));
    }

    /// `such f much a, b = <literal>:`, called with positional, keyword, and
    /// defaulted arguments, directly or through a value.
    pub(super) fn keyword_closure(&mut self, indent: usize) {
        let name = self.name("k");
        let fallback = self.int_literal();
        self.line(indent, &format!("such {name} much a, b = {fallback}:"));
        let (vars, funcs, keyword_funcs, loops) = (
            self.vars.len(),
            self.funcs.len(),
            self.keyword_funcs.len(),
            self.loops,
        );
        self.loops = 0;
        for param in ["a", "b"] {
            self.vars.push(Var {
                name: param.to_string(),
                ty: Ty::Int,
            });
        }
        let result = self.expr(Ty::Int, 1);
        self.line(indent + 1, &format!("return {result}"));
        self.vars.truncate(vars);
        self.funcs.truncate(funcs);
        self.keyword_funcs.truncate(keyword_funcs);
        self.loops = loops;
        self.line(indent, "wow");
        self.keyword_funcs.push(name.clone());
        let call = self.keyword_call(1);
        self.line(indent, &format!("bark {call}"));
    }

    /// A call of a keyword closure, through a value or not.
    pub(super) fn keyword_call(&mut self, depth: usize) -> String {
        let func = self.rng.pick(&self.keyword_funcs).clone();
        let callee = if self.rng.chance(30) {
            format!("[{func}][0]")
        } else {
            func
        };
        let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
        match self.rng.below(4) {
            0 => format!("{callee}({a})"),
            1 => format!("{callee}({a}, b = {b})"),
            2 => format!("{callee}(b = {b}, a = {a})"),
            _ => format!("{callee}(many [{a}], b = {b})"),
        }
    }
}
