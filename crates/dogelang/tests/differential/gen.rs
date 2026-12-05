//! A seeded generator of small, well-formed Doge programs: typed expressions over
//! Int, Float, Str, Bool, List and Dict, lambdas, comprehensions, and spreads,
//! control flow, closures that capture and mutate, and `pls`/`oh no`. Each seed yields one self-contained case: its
//! globals, a `case_<seed>` function, and a guarded call that prints the result
//! or the caught error, so a batch of cases can share one compiled program.

/// Constructs the engines are known to disagree on, kept out of generated
/// programs until the audit item is fixed. Flip one to `true` when its fix lands.
pub struct Knobs {
    /// D3: an indexed assignment whose target (its key, or the read of an augmented
    /// assignment) and right-hand side can both print or fail.
    pub assignment_side_effects: bool,
    /// F1: a slice step near the Int64 limits, which overflows the index walk.
    pub huge_slice_steps: bool,
}

pub const KNOBS: Knobs = Knobs {
    assignment_side_effects: false,
    huge_slice_steps: true,
};

const MAX_EXPR_DEPTH: usize = 3;
const MAX_BLOCK_DEPTH: usize = 2;
const LOOP_BOUND: usize = 3;

/// SplitMix64: tiny, fast, and the same sequence on every platform.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn int_in(&mut self, low: i64, high: i64) -> i64 {
        low + self.below((high - low + 1) as usize) as i64
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Int,
    Float,
    Str,
    Bool,
    List,
    Dict,
}

const TYPES: [Ty; 6] = [Ty::Int, Ty::Float, Ty::Str, Ty::Bool, Ty::List, Ty::Dict];

struct Var {
    name: String,
    ty: Ty,
}

/// One case under construction. Variables only ever hold their declared type,
/// so most expressions are well typed and the program runs deep before it fails.
struct Case {
    rng: Rng,
    seed: u64,
    vars: Vec<Var>,
    /// Closures taking and returning an Int.
    funcs: Vec<String>,
    /// Loop nesting, so `bork`/`continue` appear only inside a loop.
    loops: usize,
    fresh: usize,
    out: String,
}

/// The source of one case: top-level globals, `case_<seed>`, and its guarded call.
pub fn case(seed: u64) -> String {
    let mut case = Case {
        rng: Rng::new(seed),
        seed,
        vars: Vec::new(),
        funcs: Vec::new(),
        loops: 0,
        fresh: 0,
        out: String::new(),
    };
    case.program();
    case.out
}

/// A whole program running `seeds` in order, each case's output headed by its seed.
pub fn batch(seeds: &[u64]) -> String {
    let mut program = String::new();
    for &seed in seeds {
        program.push_str(&case(seed));
    }
    program.push_str("wow\n");
    program
}

/// The header line `batch` prints before each case's output.
pub fn case_header(seed: u64) -> String {
    format!("-- case {seed}")
}

impl Case {
    fn program(&mut self) {
        let seed = self.seed;
        self.line(0, &format!("bark \"{}\"", case_header(seed)));
        let tap = format!("tap_{seed}");
        self.line(0, &format!("such {tap} much v:"));
        self.line(1, "bark \"tap {v}\"");
        self.line(1, "return v");
        self.line(0, "wow");
        let globals = self.rng.int_in(0, 2);
        for _ in 0..globals {
            let ty = *self.rng.pick(&TYPES);
            let name = self.name("g");
            let value = self.leaf(ty);
            self.line(0, &format!("such {name} = {value}"));
            self.vars.push(Var { name, ty });
        }
        self.line(0, &format!("such case_{seed}:"));
        let locals = self.rng.int_in(2, 4);
        for _ in 0..locals {
            self.declare(1);
        }
        let statements = self.rng.int_in(3, 8);
        for _ in 0..statements {
            self.statement(1, 0);
        }
        let ty = *self.rng.pick(&TYPES);
        let result = self.expr(ty, 0);
        self.line(1, &format!("return {result}"));
        self.line(0, "wow");
        self.line(0, "pls");
        self.line(1, &format!("bark case_{seed}()"));
        self.line(0, "oh no err!");
        self.line(1, "bark \"oh no {err.type}: {err.message}\"");
    }

    fn line(&mut self, indent: usize, text: &str) {
        for _ in 0..indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn name(&mut self, prefix: &str) -> String {
        self.fresh += 1;
        format!("{prefix}{}_{}", self.fresh, self.seed)
    }

    fn tap(&self) -> String {
        format!("tap_{}", self.seed)
    }

    fn declare(&mut self, indent: usize) {
        let ty = *self.rng.pick(&TYPES);
        let name = self.name("v");
        let value = self.expr(ty, 0);
        self.line(indent, &format!("such {name} = {value}"));
        self.vars.push(Var { name, ty });
    }

    fn var_of(&mut self, ty: Ty) -> Option<String> {
        let matching: Vec<&Var> = self.vars.iter().filter(|var| var.ty == ty).collect();
        if matching.is_empty() {
            return None;
        }
        Some(self.rng.pick(&matching).name.clone())
    }

    fn statement(&mut self, indent: usize, depth: usize) {
        let nested = depth < MAX_BLOCK_DEPTH;
        match self.rng.below(16) {
            0 | 1 => {
                let ty = *self.rng.pick(&TYPES);
                let value = self.expr(ty, 0);
                self.line(indent, &format!("bark {value}"));
            }
            2 | 3 => self.assign(indent),
            4 => self.augmented(indent),
            5 if nested => self.if_chain(indent, depth),
            6 if nested => self.for_loop(indent, depth),
            7 if nested => self.while_loop(indent, depth),
            8 if nested => self.guarded(indent, depth),
            9 => self.closure(indent),
            10 => self.collection_update(indent),
            11 => self.method_call(indent),
            12 if self.loops > 0 => {
                let cond = self.expr(Ty::Bool, 1);
                let jump = if self.rng.chance(50) {
                    "bork"
                } else {
                    "continue"
                };
                self.line(indent, &format!("if {cond}:"));
                self.line(indent + 1, jump);
            }
            13 if depth > 0 => {
                let cond = self.expr(Ty::Bool, 1);
                let ty = *self.rng.pick(&TYPES);
                let value = self.expr(ty, 1);
                self.line(indent, &format!("if {cond}:"));
                self.line(indent + 1, &format!("return {value}"));
            }
            14 => {
                let message = self.expr(Ty::Str, 1);
                let cond = self.expr(Ty::Bool, 1);
                self.line(indent, &format!("if {cond}:"));
                self.line(indent + 1, &format!("bonk {message}"));
            }
            _ => self.declare(indent),
        }
    }

    fn assign(&mut self, indent: usize) {
        if self.vars.is_empty() {
            return self.declare(indent);
        }
        let at = self.rng.below(self.vars.len());
        let (name, ty) = (self.vars[at].name.clone(), self.vars[at].ty);
        let value = self.expr(ty, 0);
        let keyword = if self.rng.chance(20) { "very " } else { "" };
        self.line(indent, &format!("{keyword}{name} = {value}"));
    }

    fn augmented(&mut self, indent: usize) {
        let ty = *self.rng.pick(&[Ty::Int, Ty::Float, Ty::Str, Ty::List]);
        let Some(name) = self.var_of(ty) else {
            return self.declare(indent);
        };
        let (op, operand) = match ty {
            Ty::Int => {
                let op = *self
                    .rng
                    .pick(&["+=", "-=", "*=", "//=", "%=", "&=", "|=", "^="]);
                (op, self.expr(Ty::Int, 1))
            }
            Ty::Float => {
                let op = *self.rng.pick(&["+=", "-=", "*=", "/="]);
                let operand_ty = *self.rng.pick(&[Ty::Int, Ty::Float]);
                (op, self.expr(operand_ty, 1))
            }
            _ => ("+=", self.expr(ty, 1)),
        };
        self.line(indent, &format!("{name} {op} {operand}"));
    }

    /// Names declared in a block stay inside it: after the block they may be unset.
    fn block(&mut self, indent: usize, depth: usize) {
        let (vars, funcs) = (self.vars.len(), self.funcs.len());
        let count = self.rng.int_in(1, 3);
        for _ in 0..count {
            self.statement(indent, depth);
        }
        self.vars.truncate(vars);
        self.funcs.truncate(funcs);
    }

    fn if_chain(&mut self, indent: usize, depth: usize) {
        let cond = self.expr(Ty::Bool, 0);
        self.line(indent, &format!("if {cond}:"));
        self.block(indent + 1, depth + 1);
        if self.rng.chance(40) {
            let cond = self.expr(Ty::Bool, 0);
            self.line(indent, &format!("elif {cond}:"));
            self.block(indent + 1, depth + 1);
        }
        if self.rng.chance(50) {
            self.line(indent, "else:");
            self.block(indent + 1, depth + 1);
        }
    }

    fn for_loop(&mut self, indent: usize, depth: usize) {
        let name = self.name("i");
        let source = match self.rng.below(3) {
            0 => format!("range({})", self.rng.int_in(0, LOOP_BOUND as i64)),
            1 => {
                let items = self.rng.int_in(0, LOOP_BOUND as i64);
                let items: Vec<String> = (0..items).map(|_| self.int_literal()).collect();
                format!("[{}]", items.join(", "))
            }
            _ => match self.var_of(Ty::List) {
                Some(list) => format!("{list}[:{LOOP_BOUND}]"),
                None => format!("range({LOOP_BOUND})"),
            },
        };
        self.line(indent, &format!("for {name} in {source}:"));
        self.vars.push(Var {
            name: name.clone(),
            ty: Ty::Int,
        });
        self.loops += 1;
        self.block(indent + 1, depth + 1);
        self.loops -= 1;
        self.vars.retain(|var| var.name != name);
    }

    fn while_loop(&mut self, indent: usize, depth: usize) {
        let counter = self.name("w");
        let bound = self.rng.int_in(0, LOOP_BOUND as i64);
        self.line(indent, &format!("such {counter} = 0"));
        self.line(indent, &format!("while {counter} < {bound}:"));
        self.line(indent + 1, &format!("{counter} += 1"));
        self.loops += 1;
        self.block(indent + 1, depth + 1);
        self.loops -= 1;
    }

    fn guarded(&mut self, indent: usize, depth: usize) {
        let err = self.name("e");
        self.line(indent, "pls");
        self.block(indent + 1, depth + 1);
        self.line(indent, &format!("oh no {err}!"));
        let shown = *self.rng.pick(&["type", "message"]);
        self.line(indent + 1, &format!("bark \"caught {{{err}.{shown}}}\""));
        if self.rng.chance(20) {
            self.line(indent + 1, &format!("bonk {err}"));
        }
    }

    fn closure(&mut self, indent: usize) {
        let name = self.name("f");
        let param = self.name("a");
        self.line(indent, &format!("such {name} much {param}:"));
        let (vars, funcs, loops) = (self.vars.len(), self.funcs.len(), self.loops);
        self.loops = 0;
        self.vars.push(Var {
            name: param.clone(),
            ty: Ty::Int,
        });
        if let Some(captured) = self.var_of(Ty::Int) {
            if captured != param && self.rng.chance(60) {
                self.line(indent + 1, &format!("{captured} += {param}"));
            }
        }
        if self.rng.chance(50) {
            self.statement(indent + 1, MAX_BLOCK_DEPTH);
        }
        let result = self.expr(Ty::Int, 1);
        self.line(indent + 1, &format!("return {result}"));
        self.vars.truncate(vars);
        self.funcs.truncate(funcs);
        self.loops = loops;
        self.line(indent, "wow");
        self.funcs.push(name.clone());
        let arg = self.expr(Ty::Int, 1);
        self.line(indent, &format!("bark {name}({arg})"));
    }

    fn collection_update(&mut self, indent: usize) {
        let side_effects = KNOBS.assignment_side_effects;
        if self.rng.chance(50) {
            let Some(list) = self.var_of(Ty::List) else {
                return self.declare(indent);
            };
            let index = if side_effects {
                self.expr(Ty::Int, 1)
            } else {
                self.int_literal()
            };
            let op = *self.rng.pick(&["=", "+=", "*="]);
            let value = if side_effects || op == "=" {
                self.expr(Ty::Int, 1)
            } else {
                self.int_literal()
            };
            self.line(indent, &format!("{list}[{index}] {op} {value}"));
        } else {
            let Some(dict) = self.var_of(Ty::Dict) else {
                return self.declare(indent);
            };
            let key = if side_effects {
                self.expr(Ty::Str, 1)
            } else {
                self.str_literal()
            };
            let value = self.expr(Ty::Int, 1);
            self.line(indent, &format!("{dict}[{key}] = {value}"));
        }
    }

    fn method_call(&mut self, indent: usize) {
        if let Some(list) = self.var_of(Ty::List) {
            let call = match self.rng.below(7) {
                0 => format!("append({})", self.expr(Ty::Int, 1)),
                1 => "sort()".to_string(),
                2 => "reverse()".to_string(),
                3 => "pop()".to_string(),
                4 => format!("insert({}, {})", self.int_literal(), self.expr(Ty::Int, 1)),
                5 => format!("remove({})", self.int_literal()),
                _ => format!("contains({})", self.expr(Ty::Int, 1)),
            };
            return self.line(indent, &format!("bark {list}.{call}"));
        }
        if let Some(dict) = self.var_of(Ty::Dict) {
            let call = match self.rng.below(4) {
                0 => "keys()".to_string(),
                1 => "values()".to_string(),
                2 => format!("has({})", self.str_literal()),
                _ => format!("pop({})", self.str_literal()),
            };
            return self.line(indent, &format!("bark {dict}.{call}"));
        }
        self.declare(indent);
    }

    fn expr(&mut self, ty: Ty, depth: usize) -> String {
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

    fn leaf(&mut self, ty: Ty) -> String {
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

    fn int_literal(&mut self) -> String {
        match self.rng.below(10) {
            0 => "0".to_string(),
            1 => format!("-{}", self.rng.int_in(1, 9)),
            2 => format!("{}", self.rng.int_in(9_223_372_036_854_775_000, i64::MAX)),
            3 => "123456789012345678901234567890".to_string(),
            _ => format!("{}", self.rng.int_in(1, 12)),
        }
    }

    fn float_literal(&mut self) -> String {
        self.rng
            .pick(&[
                "0.0", "0.5", "-1.25", "2.0", "0.1", "1e16", "1e-7", "3.14159", "1e300", "-0.0",
            ])
            .to_string()
    }

    fn str_literal(&mut self) -> String {
        let plain = ["\"\"", "\"a\"", "\"doge\"", "\"much wow\""];
        let escaped = [
            "\"h\\u{e9}llo\"",
            "\"tab\\there\"",
            "\"q\\\"q\"",
            "\"\\{x\\}\"",
            "\"line\\nbreak\"",
        ];
        if self.rng.chance(50) {
            self.rng.pick(&plain).to_string()
        } else {
            self.rng.pick(&escaped).to_string()
        }
    }

    fn int_expr(&mut self, depth: usize) -> String {
        match self.rng.below(13) {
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
            _ => self.leaf(Ty::Int),
        }
    }

    fn float_expr(&mut self, depth: usize) -> String {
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

    fn str_expr(&mut self, depth: usize) -> String {
        match self.rng.below(7) {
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
            _ => self.leaf(Ty::Str),
        }
    }

    fn slice(&mut self) -> String {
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

    fn bool_expr(&mut self, depth: usize) -> String {
        match self.rng.below(6) {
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
            _ => {
                let ty = *self.rng.pick(&[Ty::List, Ty::Dict]);
                let (a, b) = (self.expr(ty, depth), self.expr(ty, depth));
                format!("({a} == {b})")
            }
        }
    }

    /// `make`'s result with an Int variable `name` in scope.
    fn with_int(&mut self, name: &str, make: impl FnOnce(&mut Self) -> String) -> String {
        self.vars.push(Var {
            name: name.to_string(),
            ty: Ty::Int,
        });
        let made = make(self);
        self.vars.retain(|var| var.name != name);
        made
    }

    fn list_expr(&mut self, depth: usize) -> String {
        match self.rng.below(6) {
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
