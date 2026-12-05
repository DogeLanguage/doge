//! Typed expressions, from literals up to calls, holes, and comprehensions.

use super::{Case, Rng, Ty, Var, KNOBS, MAX_EXPR_DEPTH, TYPES};

impl Case {
    pub(super) fn expr(&mut self, ty: Ty, depth: usize) -> String {
        if depth >= MAX_EXPR_DEPTH || self.rng.chance(30) {
            return self.leaf(ty);
        }
        let deeper = depth + 1;
        if self.rng.chance(8) {
            let inner = self.expr(ty, deeper);
            return format!("{}({inner})", self.tap());
        }
        if self.rng.chance(8) {
            let cond = self.expr(Ty::Bool, deeper);
            let (a, b) = (self.expr(ty, deeper), self.expr(ty, deeper));
            return format!("({a} if {cond} else {b})");
        }
        match ty {
            Ty::Int => self.int_expr(deeper),
            Ty::Float => self.float_expr(deeper),
            Ty::Str => self.str_expr(deeper),
            Ty::Bool => self.bool_expr(deeper),
            Ty::List => self.list_expr(deeper),
            Ty::Dict => self.leaf(Ty::Dict),
        }
    }

    pub(super) fn leaf(&mut self, ty: Ty) -> String {
        if self.rng.chance(50) {
            if let Some(name) = self.var_of(ty) {
                return name;
            }
        }
        match ty {
            Ty::Int => self.int_literal(),
            Ty::Float => self.float_literal(),
            Ty::Str => self.str_literal(),
            Ty::Bool => self.rng.pick(&["true", "false"]).to_string(),
            Ty::List => {
                let items = self.rng.int_in(0, 4);
                let items: Vec<String> = (0..items).map(|_| self.int_literal()).collect();
                format!("[{}]", items.join(", "))
            }
            Ty::Dict => {
                let entries = self.rng.int_in(0, 3);
                let entries: Vec<String> = (0..entries)
                    .map(|_| format!("{}: {}", self.str_literal(), self.int_literal()))
                    .collect();
                format!("{{{}}}", entries.join(", "))
            }
        }
    }

    pub(super) fn int_literal(&mut self) -> String {
        match self.rng.below(10) {
            0 => "0".to_string(),
            1 => format!("-{}", self.rng.int_in(1, 9)),
            2 => format!("{}", self.rng.int_in(9_223_372_036_854_775_000, i64::MAX)),
            3 => "123456789012345678901234567890".to_string(),
            _ => format!("{}", self.rng.int_in(1, 12)),
        }
    }

    pub(super) fn float_literal(&mut self) -> String {
        self.rng
            .pick(&[
                "0.0", "0.5", "-1.25", "2.0", "0.1", "1e16", "1e-7", "3.14159", "1e300", "-0.0",
            ])
            .to_string()
    }

    pub(super) fn str_literal(&mut self) -> String {
        let plain = ["\"\"", "\"a\"", "\"doge\"", "\"much wow\""];
        let escaped = [
            "\"h\\u{e9}llo\"",
            "\"tab\\there\"",
            "\"q\\\"q\"",
            "\"\\{x\\}\"",
            "\"line\\nbreak\"",
            "r\"\\d+{x}\"",
        ];
        if self.rng.chance(50) {
            self.rng.pick(&plain).to_string()
        } else {
            self.rng.pick(&escaped).to_string()
        }
    }

    pub(super) fn int_expr(&mut self, depth: usize) -> String {
        match self.rng.below(16) {
            0..=2 => {
                let op = *self.rng.pick(&["+", "-", "*", "//", "%"]);
                let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
                format!("({a} {op} {b})")
            }
            3 => {
                let op = *self.rng.pick(&["&", "|", "^"]);
                let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
                format!("({a} {op} {b})")
            }
            4 => {
                let op = *self.rng.pick(&["<<", ">>"]);
                let a = self.expr(Ty::Int, depth);
                format!("({a} {op} {})", self.rng.int_in(0, 8))
            }
            5 => {
                let base = self.leaf(Ty::Int);
                format!("({base} ** {})", self.rng.int_in(0, 3))
            }
            6 => {
                let op = *self.rng.pick(&["-", "~"]);
                format!("({op}{})", self.expr(Ty::Int, depth))
            }
            7 => {
                let ty = *self.rng.pick(&[Ty::Str, Ty::List, Ty::Dict]);
                format!("len({})", self.expr(ty, depth))
            }
            8 => match self.rng.below(3) {
                0 => format!("int({})", self.expr(Ty::Float, depth)),
                1 => format!("int({})", self.expr(Ty::Bool, depth)),
                _ => format!("int(str({}))", self.expr(Ty::Int, depth)),
            },
            9 => {
                let (list, index) = (self.expr(Ty::List, depth), self.expr(Ty::Int, depth));
                format!("{list}[{index}]")
            }
            10 if !self.funcs.is_empty() => {
                let func = self.rng.pick(&self.funcs).clone();
                let arg = self.expr(Ty::Int, depth);
                if self.rng.chance(30) {
                    format!("{func}(many [{arg}])")
                } else {
                    format!("{func}({arg})")
                }
            }
            11 => {
                let param = self.name("p");
                let arg = self.expr(Ty::Int, depth);
                let body = self.with_int(&param, |case| case.expr(Ty::Int, depth));
                format!("(much {param}: {body})({arg})")
            }
            13 if !self.keyword_funcs.is_empty() => self.keyword_call(depth),
            14 if self.classes => {
                let object = self.object(depth);
                match self.rng.below(5) {
                    0 => format!("{object}.bump()"),
                    1 => format!("{object}.bump(by = {})", self.expr(Ty::Int, depth)),
                    2 => {
                        let prefix = *self.rng.pick(&["K", "S"]);
                        format!("{}.C", self.class(prefix))
                    }
                    3 => format!("{object}.C"),
                    _ => format!("{object}.v"),
                }
            }
            15 => {
                let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
                match self.rng.below(2) {
                    0 => format!("len({{{a}, {b}, {a}}})"),
                    _ => format!("len(set({}))", self.expr(Ty::List, depth)),
                }
            }
            _ => self.leaf(Ty::Int),
        }
    }

    pub(super) fn float_expr(&mut self, depth: usize) -> String {
        match self.rng.below(6) {
            0 | 1 => {
                let op = *self.rng.pick(&["+", "-", "*", "/", "//", "%"]);
                let a = self.expr(Ty::Float, depth);
                let other = *self.rng.pick(&[Ty::Int, Ty::Float]);
                let b = self.expr(other, depth);
                format!("({a} {op} {b})")
            }
            2 => {
                let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
                format!("({a} / {b})")
            }
            3 => {
                let ty = *self.rng.pick(&[Ty::Int, Ty::Float]);
                format!("float(str({}))", self.expr(ty, depth))
            }
            4 => {
                let base = self.leaf(Ty::Float);
                format!("({base} ** {})", self.rng.int_in(0, 3))
            }
            _ => self.leaf(Ty::Float),
        }
    }

    pub(super) fn str_expr(&mut self, depth: usize) -> String {
        match self.rng.below(10) {
            0 => {
                let (a, b) = (self.expr(Ty::Str, depth), self.expr(Ty::Str, depth));
                format!("({a} + {b})")
            }
            1 => {
                let ty = *self.rng.pick(&TYPES);
                format!("str({})", self.expr(ty, depth))
            }
            2 => {
                let (ta, tb) = (*self.rng.pick(&TYPES), *self.rng.pick(&TYPES));
                let (a, b) = (self.expr(ta, depth), self.expr(tb, depth));
                format!("\"<{{{a}}}|{{{b}}}>\"")
            }
            3 => {
                let (s, index) = (self.expr(Ty::Str, depth), self.expr(Ty::Int, depth));
                format!("{s}[{index}]")
            }
            4 => {
                let s = self.expr(Ty::Str, depth);
                format!("{s}[{}]", self.slice())
            }
            5 => {
                let s = self.expr(Ty::Str, depth);
                format!("({s} * {})", self.rng.int_in(0, 3))
            }
            7 => self.formatted(depth),
            8 => {
                let amount =
                    *self
                        .rng
                        .pick(&["\"1.25\"", "\"0.10\"", "\"-3\"", "\"19.99\"", "\"1e3\""]);
                let op = *self.rng.pick(&["+", "-", "*", "/", "//", "%"]);
                let other = if self.rng.chance(15) {
                    Ty::Float
                } else {
                    Ty::Int
                };
                let operand = self.expr(other, depth);
                format!("str(dec({amount}) {op} {operand})")
            }
            9 if self.classes => format!("str({})", self.object(depth)),
            _ => self.leaf(Ty::Str),
        }
    }

    /// A hole with a format spec that suits its value.
    pub(super) fn formatted(&mut self, depth: usize) -> String {
        let (value, spec) = match self.rng.below(3) {
            0 => {
                let specs = [
                    ">6", "<4", "^5", "03", "+", ",", "_", "x", "X", "o", "b", ".2f", "e", "+06",
                    "*>8,",
                ];
                (self.expr(Ty::Int, depth), *self.rng.pick(&specs))
            }
            1 => {
                let specs = [
                    ".2f", ".0f", "e", ".3e", ".1%", ">9.2f", ",.1f", "+.3f", "08.2f", "%",
                ];
                (self.expr(Ty::Float, depth), *self.rng.pick(&specs))
            }
            _ => {
                let specs = [">5", "<5", "^7", "-^7", "=<6"];
                (self.expr(Ty::Str, depth), *self.rng.pick(&specs))
            }
        };
        format!("\"[{{{value}:{spec}}}]\"")
    }

    pub(super) fn slice(&mut self) -> String {
        let bound = |rng: &mut Rng| {
            if rng.chance(30) {
                String::new()
            } else {
                rng.int_in(-5, 6).to_string()
            }
        };
        let (start, stop) = (bound(&mut self.rng), bound(&mut self.rng));
        if self.rng.chance(40) {
            let steps: &[i64] = if KNOBS.huge_slice_steps {
                &[-3, -2, -1, 1, 2, 3, i64::MAX, i64::MIN]
            } else {
                &[-3, -2, -1, 1, 2, 3]
            };
            let step = *self.rng.pick(steps);
            format!("{start}:{stop}:{step}")
        } else {
            format!("{start}:{stop}")
        }
    }

    pub(super) fn bool_expr(&mut self, depth: usize) -> String {
        match self.rng.below(8) {
            0 | 1 => {
                let ty = *self.rng.pick(&[Ty::Int, Ty::Float, Ty::Str]);
                let other = if ty == Ty::Str {
                    Ty::Str
                } else {
                    *self.rng.pick(&[Ty::Int, Ty::Float])
                };
                let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                let (a, b) = (self.expr(ty, depth), self.expr(other, depth));
                format!("({a} {op} {b})")
            }
            2 => {
                let op = *self.rng.pick(&["and", "or"]);
                let (a, b) = (self.expr(Ty::Bool, depth), self.expr(Ty::Bool, depth));
                format!("({a} {op} {b})")
            }
            3 => format!("(not {})", self.expr(Ty::Bool, depth)),
            4 => {
                let op = *self.rng.pick(&["in", "not in"]);
                match self.rng.below(3) {
                    0 => {
                        let (x, xs) = (self.expr(Ty::Int, depth), self.expr(Ty::List, depth));
                        format!("({x} {op} {xs})")
                    }
                    1 => {
                        let (k, d) = (self.expr(Ty::Str, depth), self.expr(Ty::Dict, depth));
                        format!("({k} {op} {d})")
                    }
                    _ => {
                        let (a, b) = (self.expr(Ty::Str, depth), self.expr(Ty::Str, depth));
                        format!("({a} {op} {b})")
                    }
                }
            }
            6 if self.classes => {
                let (a, b) = (self.object(depth), self.object(depth));
                match self.rng.below(4) {
                    0 => format!("({a} == {b})"),
                    1 => format!("({a} != {b})"),
                    2 => format!("({a} in [{b}, {}])", self.object(depth)),
                    _ => format!("isa({a}, {})", self.class("S")),
                }
            }
            7 => {
                let (x, a, b) = (
                    self.expr(Ty::Int, depth),
                    self.expr(Ty::Int, depth),
                    self.expr(Ty::Int, depth),
                );
                match self.rng.below(2) {
                    0 => format!("({x} in {{{a}, {b}}})"),
                    _ => format!("({{{a}, {b}}} == set([{b}, {x}]))"),
                }
            }
            _ => {
                let ty = *self.rng.pick(&[Ty::List, Ty::Dict]);
                let (a, b) = (self.expr(ty, depth), self.expr(ty, depth));
                format!("({a} == {b})")
            }
        }
    }

    /// `make`'s result with an Int variable `name` in scope.
    pub(super) fn with_int(
        &mut self,
        name: &str,
        make: impl FnOnce(&mut Self) -> String,
    ) -> String {
        self.vars.push(Var {
            name: name.to_string(),
            ty: Ty::Int,
        });
        let made = make(self);
        self.vars.retain(|var| var.name != name);
        made
    }

    pub(super) fn list_expr(&mut self, depth: usize) -> String {
        match self.rng.below(7) {
            6 => {
                let (a, b) = (self.expr(Ty::Int, depth), self.expr(Ty::Int, depth));
                let other = self.expr(Ty::List, depth);
                let op = *self.rng.pick(&["|", "&", "-", "^"]);
                format!("sorted({{{a}, {b}}} {op} set({other}))")
            }
            0 => {
                let (a, b) = (self.expr(Ty::List, depth), self.expr(Ty::List, depth));
                format!("({a} + {b})")
            }
            1 => {
                let list = self.expr(Ty::List, depth);
                format!("{list}[{}]", self.slice())
            }
            2 => format!(
                "range({}, {})",
                self.rng.int_in(-2, 2),
                self.rng.int_in(0, 5)
            ),
            3 => {
                let item = self.expr(Ty::Int, depth);
                format!("([{item}] * {})", self.rng.int_in(0, 3))
            }
            4 => {
                let source = self.expr(Ty::List, depth);
                let name = self.name("_c");
                self.with_int(&name, |case| {
                    let item = case.expr(Ty::Int, depth);
                    let filter = match case.rng.chance(50) {
                        true => format!(" if {}", case.expr(Ty::Bool, depth)),
                        false => String::new(),
                    };
                    format!("[{item} for {name} in {source}{filter}]")
                })
            }
            _ => match self.var_of(Ty::Dict) {
                Some(dict) => format!("{dict}.values()"),
                None => self.leaf(Ty::List),
            },
        }
    }
}
