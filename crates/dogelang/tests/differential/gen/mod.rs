//! A seeded generator of small, well-formed Doge programs: typed expressions over
//! Int, Float, Str, Bool, List and Dict, Sets, Decimals, format specs, raw and
//! multiline strings, lambdas, comprehensions, and spreads; control flow,
//! closures that capture and mutate, keyword and default arguments called
//! directly and through values, `pls`/`oh no`/`anyway`; and a class with a
//! constant, `show` and `equals` hooks, a subclass calling `super` in a lambda,
//! and an error class caught by `isa`. Each seed yields one self-contained case:
//! its globals and classes, a `case_<seed>` function, and a guarded call that
//! prints the result or the caught error, so a batch of cases can share one
//! compiled program.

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
    assignment_side_effects: true,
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
    /// Closures taking an Int `a` and an Int `b` that defaults, returning an Int.
    keyword_funcs: Vec<String>,
    /// Whether the case defines its classes.
    classes: bool,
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
        keyword_funcs: Vec::new(),
        classes: false,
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
        if self.rng.chance(50) {
            self.classes();
        }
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
        if ty == Ty::Str && self.rng.chance(15) {
            self.line(indent, &format!("such {name} = \"\"\""));
            self.line(indent + 1, "much \\{ {1 + 1}");
            self.line(indent + 2, "wow \\t");
            self.line(indent + 1, "\"\"\"");
            self.vars.push(Var { name, ty });
            return;
        }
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
        match self.rng.below(20) {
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
            15 => self.keyword_closure(indent),
            16 if nested && self.classes => self.raise_own(indent, depth),
            17 if nested => self.cleanup(indent, depth),
            18 if self.classes => {
                let shown = match self.rng.below(3) {
                    0 => self.object(1),
                    1 => format!("[{}, {}]", self.object(1), self.object(1)),
                    _ => format!("\"{{{}}}\"", self.object(1)),
                };
                self.line(indent, &format!("bark {shown}"));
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
        let (vars, funcs, keyword_funcs) =
            (self.vars.len(), self.funcs.len(), self.keyword_funcs.len());
        let count = self.rng.int_in(1, 3);
        for _ in 0..count {
            self.statement(indent, depth);
        }
        self.vars.truncate(vars);
        self.funcs.truncate(funcs);
        self.keyword_funcs.truncate(keyword_funcs);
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
        let keyword_funcs = self.keyword_funcs.len();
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
        self.keyword_funcs.truncate(keyword_funcs);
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
}

mod expr;
mod features;
