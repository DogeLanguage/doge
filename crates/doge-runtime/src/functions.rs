use std::cell::RefCell;
use std::rc::Rc;

use crate::bind::{CallArgs, Signature};
use crate::error::{DogeError, DogeResult, ErrorKind};
use crate::methods::builtin_method;
use crate::objects::no_such_method;
use crate::value::{Cell, FunctionData, Value};

/// How a compiled `pls` with an `anyway` block was left, held while the
/// cleanup runs and resumed after it.
pub enum Jump {
    Normal,
    Return(Value),
    Break,
    Continue,
}

pub fn cell_get(cell: &Cell) -> Value {
    cell.borrow().clone()
}

pub fn cell_set(cell: &Cell, value: Value) {
    *cell.borrow_mut() = value;
}

pub fn new_cell(value: Value) -> Cell {
    Rc::new(RefCell::new(value))
}

/// A global's value, or a catchable `NameError` when nothing has set it yet: a
/// function can run before the top level reaches the line that sets it.
pub fn global_ref<'a>(slot: &'a Option<Value>, name: &str) -> DogeResult<&'a Value> {
    slot.as_ref().ok_or_else(|| not_set(name))
}

/// [`global_ref`], cloned.
pub fn global_get(slot: &Option<Value>, name: &str) -> DogeResult<Value> {
    global_ref(slot, name).cloned()
}

/// The cell a global that a top-level loop binds afresh holds, for a function
/// defined in that loop to capture.
pub fn global_cell(slot: &Option<Cell>, name: &str) -> DogeResult<Cell> {
    slot.clone().ok_or_else(|| not_set(name))
}

/// The value in the cell of such a global.
pub fn global_cell_get(slot: &Option<Cell>, name: &str) -> DogeResult<Value> {
    slot.as_ref().map(cell_get).ok_or_else(|| not_set(name))
}

/// Reassign such a global: into its current cell, which a function defined in
/// the same pass shares, or a new one when nothing set it yet.
pub fn global_cell_set(slot: &mut Option<Cell>, value: Value) {
    match slot {
        Some(cell) => cell_set(cell, value),
        None => *slot = Some(new_cell(value)),
    }
}

/// Reading a name whose binding has not run yet.
#[cold]
#[inline(never)]
pub fn not_set(name: &str) -> DogeError {
    DogeError::new(ErrorKind::NameError, format!("doge has not set {name} yet")).with_hint(format!(
        "make sure the line that sets {name} runs before this one"
    ))
}

/// A class unwraps like a function (its `fn_id` is a constructor arm). Calling
/// anything else is a catchable `TypeError`.
pub fn callee_function(value: &Value) -> DogeResult<Rc<FunctionData>> {
    match value {
        Value::Function(f) | Value::Class(f) => Ok(Rc::clone(f)),
        other => Err(DogeError::type_error(format!(
            "cannot call {}: it is not a function",
            other.describe()
        ))),
    }
}

/// Must read the same as the compiler's `arity_phrase` (guard
/// `arity_wording_parity`).
pub(crate) fn arity_phrase(subject: &str, min: usize, max: Option<usize>, got: usize) -> String {
    let noun = |count: usize| if count == 1 { "argument" } else { "arguments" };
    let accepts = match max {
        Some(max) if max == min => format!("{min} {}", noun(min)),
        Some(max) if max == min.saturating_add(1) => format!("{min} or {max} arguments"),
        Some(max) => format!("{min} to {max} arguments"),
        None => format!("at least {min} {}", noun(min)),
    };
    format!("{subject} takes {accepts}, got {got}")
}

/// `max` is `None` when the function is variadic.
pub fn function_arity_error(name: &str, min: usize, max: Option<usize>, got: usize) -> DogeError {
    DogeError::type_error(arity_phrase(name, min, max, got))
}

/// `many value` among a call's arguments: the List's items join `args`, and
/// anything else is a catchable `TypeError`.
pub fn spread_into(args: &mut Vec<Value>, value: Value) -> DogeResult<()> {
    match value {
        Value::List(items) => {
            args.extend(items.borrow().iter().cloned());
            Ok(())
        }
        other => Err(crate::args::needs(
            "many",
            "a List to spread into the arguments",
            &other,
        )),
    }
}

/// Binds a call through a value to a user function's or method's parameters
/// `names` (the last `defaults.len()` with a default) and its `rest`, by
/// [`Signature::bind_filled`]. A default is evaluated only when its parameter
/// gets no argument, and fresh each call.
pub fn bind_args<const N: usize>(
    label: &str,
    args: CallArgs,
    names: &[&str],
    defaults: &[fn() -> DogeResult<Value>],
    rest: Option<&str>,
) -> DogeResult<[Value; N]> {
    let required = names.len().saturating_sub(defaults.len());
    let signature = Signature::named(names, required, rest);
    let values = signature.bind_filled(label, args, |at| {
        match at.checked_sub(required).and_then(|i| defaults.get(i)) {
            Some(default) => default(),
            None => Ok(Value::None),
        }
    })?;
    #[expect(
        clippy::expect_used,
        reason = "codegen sizes N as the parameters plus the variadic List, all bound above"
    )]
    Ok(<[Value; N]>::try_from(values)
        .expect("compiler bug: a dispatcher arm destructures a different slot count"))
}

pub type MethodArm<E> = fn(Value, CallArgs, &mut E) -> DogeResult;

pub type FunctionArm<E> = fn(&FunctionData, CallArgs, &mut E) -> DogeResult;

/// `classes` is indexed by class id and lists every method an instance responds to,
/// inherited ones included, sorted by name; `lineage` is indexed by class id too;
/// `functions` is sorted by `fn_id`.
pub struct Dispatch<E: 'static> {
    pub classes: &'static [&'static [Method<E>]],
    pub lineage: &'static [Lineage],
    pub functions: &'static [(u32, FunctionArm<E>)],
}

/// Where one class sits in the program: its parent's class id, and the `fn_id`
/// its class value carries (its constructor's arm).
pub struct Lineage {
    pub parent: Option<u32>,
    pub ctor: u32,
}

/// What the runtime needs from the engine running a program: a call through a
/// function value (a `key` function, a `show` hook), and the class tree (`isa`,
/// whether a class has a hook).
pub trait Engine {
    fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult;

    /// Whether the class with id `class_id` is the class whose value carries
    /// `ctor`, or inherits from it at any depth.
    fn inherits(&self, class_id: u32, ctor: u32) -> bool;

    /// Whether an instance of class `class_id` has the method `name`, its own or
    /// an inherited one.
    fn has_method(&self, class_id: u32, name: &str) -> bool;
}

/// The engine of code that runs no program: no function value can be called, and
/// no class exists. Runtime tests compare and display with it.
#[cfg(test)]
pub(crate) struct NoProgram;

#[cfg(test)]
impl Engine for NoProgram {
    fn call(&mut self, _: Value, _: Vec<Value>) -> DogeResult {
        Err(DogeError::type_error("no program runs here"))
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

/// A test engine whose function calls run the closure; no class exists.
#[cfg(test)]
pub(crate) struct Calls<F>(pub(crate) F);

#[cfg(test)]
impl<F: FnMut(Value, Vec<Value>) -> DogeResult> Engine for Calls<F> {
    fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult {
        (self.0)(callee, args)
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

/// The compiled program's [`Engine`]: its dispatch tables and its globals.
pub struct DispatchEngine<'a, E: 'static> {
    dispatch: &'a Dispatch<E>,
    env: &'a mut E,
}

impl<E> Engine for DispatchEngine<'_, E> {
    fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult {
        self.dispatch.call_value(callee, args.into(), self.env)
    }

    fn has_method(&self, class_id: u32, name: &str) -> bool {
        self.dispatch.has_method(class_id, name)
    }

    fn inherits(&self, class_id: u32, ctor: u32) -> bool {
        let mut class = Some(class_id);
        while let Some(link) = class.and_then(|id| self.dispatch.lineage.get(id as usize)) {
            if link.ctor == ctor {
                return true;
            }
            class = link.parent;
        }
        false
    }
}

pub struct Method<E: 'static> {
    key: u64,
    name: &'static str,
    arm: MethodArm<E>,
}

impl<E> Method<E> {
    pub const fn new(name: &'static str, arm: MethodArm<E>) -> Self {
        Method {
            key: name_key(name),
            name,
            arm,
        }
    }
}

const KEY_BYTES: usize = 8;

/// A class with at most this many methods is scanned in order: on a table this short that beats
/// a binary search, whose branches the CPU cannot predict.
const LINEAR_SCAN_MAX: usize = 12;

/// A name's first [`KEY_BYTES`] bytes, big-endian and zero-padded: names sorted by `str` order
/// have non-decreasing keys, and two names of the same length up to `KEY_BYTES` are equal
/// exactly when their keys are. A lookup compares integers and reads only a longer name.
const fn name_key(name: &str) -> u64 {
    let mut key = [0; KEY_BYTES];
    let mut bytes = name.as_bytes();
    let mut slots: &mut [u8] = &mut key;
    while let ([byte, rest @ ..], [slot, more @ ..]) = (bytes, slots) {
        *slot = *byte;
        (bytes, slots) = (rest, more);
    }
    u64::from_be_bytes(key)
}

impl<E> Dispatch<E> {
    pub fn engine<'a>(&'a self, env: &'a mut E) -> DispatchEngine<'a, E> {
        DispatchEngine {
            dispatch: self,
            env,
        }
    }

    fn method(&self, class_id: u32, name: &str) -> Option<MethodArm<E>> {
        let methods = self.classes.get(class_id as usize)?;
        let key = name_key(name);
        let start = if methods.len() > LINEAR_SCAN_MAX {
            methods.partition_point(|m| m.key < key)
        } else {
            0
        };
        methods
            .iter()
            .skip(start)
            .find(|m| {
                m.key == key
                    && m.name.len() == name.len()
                    && (name.len() <= KEY_BYTES || m.name == name)
            })
            .map(|m| m.arm)
    }

    pub fn has_method(&self, class_id: u32, name: &str) -> bool {
        self.method(class_id, name).is_some()
    }

    /// The id of the class whose value carries the constructor `ctor`.
    pub fn class_of(&self, ctor: u32) -> Option<u32> {
        let at = self.lineage.iter().position(|link| link.ctor == ctor)?;
        u32::try_from(at).ok()
    }

    /// A non-object receiver goes to [`builtin_method`], which calls a function
    /// argument back through [`Dispatch::call_value`].
    pub fn call_method(&self, recv: Value, name: &str, args: CallArgs, env: &mut E) -> DogeResult {
        let class_id = match &recv {
            Value::Object(o) => o.borrow().class_id,
            _ => return self.call_builtin_method(recv, name, args, env),
        };
        match self.method(class_id, name) {
            Some(arm) => arm(recv, args, env),
            None => Err(no_such_method(&recv, name)),
        }
    }

    /// `recv.name(args)`, where `member` is what reading `recv.name` finds
    /// before a method ([`member_value`](crate::member_value)): that value is
    /// called, else the method `name`.
    pub fn call_member(
        &self,
        (recv, name): (Value, &str),
        member: Option<DogeResult>,
        args: CallArgs,
        env: &mut E,
    ) -> DogeResult {
        match member {
            Some(callee) => self.call_value(callee?, args, env),
            None => self.call_method(recv, name, args, env),
        }
    }

    // Out of line so the object path above stays small enough to inline.
    #[inline(never)]
    fn call_builtin_method(
        &self,
        recv: Value,
        name: &str,
        args: CallArgs,
        env: &mut E,
    ) -> DogeResult {
        builtin_method(&recv, name, args, &mut self.engine(env))
    }

    pub fn call_value(&self, callee: Value, args: CallArgs, env: &mut E) -> DogeResult {
        if let Value::BoundMethod(m) = &callee {
            return self.call_method(m.receiver.clone(), &m.method, args, env);
        }
        let f = callee_function(&callee)?;
        let arm = self
            .functions
            .binary_search_by_key(&f.fn_id, |(id, _)| *id)
            .ok()
            .and_then(|at| self.functions.get(at));
        match arm {
            Some((_, arm)) => arm(&f, args, env),
            None => Err(DogeError::type_error("very confuse. much function.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn cell_round_trips_and_shares() {
        let cell: Cell = Rc::new(std::cell::RefCell::new(Value::int(1)));
        assert!(crate::values_equal(&cell_get(&cell), &Value::int(1)));
        let shared = Rc::clone(&cell);
        cell_set(&cell, Value::int(2));
        assert!(crate::values_equal(&cell_get(&shared), &Value::int(2)));
    }

    #[test]
    fn callee_function_unwraps_a_function() {
        let f = Value::function(3, "greet", vec![]);
        let got = callee_function(&f).expect("a function");
        assert_eq!(got.fn_id, 3);
    }

    #[test]
    fn calling_a_non_function_is_a_catchable_type_error() {
        let err = callee_function(&Value::int(1)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(err.message, "cannot call an Int: it is not a function");
    }

    #[test]
    fn function_arity_error_matches_the_user_wording() {
        assert_eq!(
            function_arity_error("greet", 2, Some(2), 1).message,
            "greet takes 2 arguments, got 1"
        );
        assert_eq!(
            function_arity_error("f", 1, Some(1), 0).message,
            "f takes 1 argument, got 0"
        );
    }

    fn texts<const N: usize>(values: [Value; N]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    const GREET: &[&str] = &["name", "mood"];

    #[test]
    fn bind_args_fills_defaults_only_for_missing_slots() {
        fn mood() -> DogeResult<Value> {
            Ok(Value::str("happy"))
        }
        fn broken() -> DogeResult<Value> {
            Err(DogeError::type_error("default evaluated"))
        }
        let args = vec![Value::str("kabosu")].into();
        let bound: [Value; 2] = bind_args("greet", args, GREET, &[mood], None).unwrap();
        assert_eq!(texts(bound), ["kabosu", "happy"]);
        let args = vec![Value::str("kabosu"), Value::str("sleepy")].into();
        let bound: [Value; 2] = bind_args("greet", args, GREET, &[broken], None).unwrap();
        assert_eq!(texts(bound), ["kabosu", "sleepy"]);
        let err = bind_args::<2>("greet", vec![Value::int(1)].into(), GREET, &[broken], None);
        assert_eq!(err.unwrap_err().message, "default evaluated");
    }

    #[test]
    fn bind_args_binds_keywords_then_fills_the_rest_from_defaults() {
        fn mood() -> DogeResult<Value> {
            Ok(Value::str("happy"))
        }
        let args = CallArgs::keyed(Vec::new(), vec![("name", Value::str("cheems"))]);
        let bound: [Value; 2] = bind_args("greet", args, GREET, &[mood], None).unwrap();
        assert_eq!(texts(bound), ["cheems", "happy"]);
        let args = CallArgs::keyed(
            vec![Value::int(1), Value::int(2)],
            vec![("host", Value::None)],
        );
        let err = bind_args::<2>("party", args, &["host"], &[], Some("guests")).unwrap_err();
        assert_eq!(err.message, "party got parameter host twice");
    }

    #[test]
    fn bind_args_packs_the_variadic() {
        fn step() -> DogeResult<Value> {
            Ok(Value::int(1))
        }
        let names = &["start", "step"];
        let args = (1..=4).map(Value::int).collect::<Vec<_>>().into();
        let bound: [Value; 3] = bind_args("tally", args, names, &[step], Some("rest")).unwrap();
        assert_eq!(texts(bound), ["1", "2", "[3, 4]"]);
        let args = vec![Value::int(7)].into();
        let bound: [Value; 3] = bind_args("tally", args, names, &[step], Some("rest")).unwrap();
        assert_eq!(texts(bound), ["7", "1", "[]"]);
    }

    #[test]
    fn bind_args_reports_the_arity_error() {
        let too_few = bind_args::<2>("party", CallArgs::default(), &["host"], &[], Some("guests"));
        let too_few = too_few.unwrap_err();
        assert_eq!(too_few.kind, ErrorKind::TypeError);
        assert_eq!(too_few.message, "party takes at least 1 argument, got 0");
        let args = vec![Value::None, Value::None, Value::None].into();
        let too_many = bind_args::<2>("A.go", args, GREET, &[|| Ok(Value::None)], None);
        assert_eq!(
            too_many.unwrap_err().message,
            "A.go takes 1 or 2 arguments, got 3"
        );
    }

    #[test]
    fn function_arity_error_reports_ranges_and_variadics() {
        assert_eq!(
            function_arity_error("greet", 1, Some(3), 4).message,
            "greet takes 1 to 3 arguments, got 4"
        );
        assert_eq!(
            function_arity_error("greet", 1, Some(2), 0).message,
            "greet takes 1 or 2 arguments, got 0"
        );
        assert_eq!(
            function_arity_error("party", 1, None, 0).message,
            "party takes at least 1 argument, got 0"
        );
    }

    type Calls = Vec<String>;

    fn speak(recv: Value, args: CallArgs, calls: &mut Calls) -> DogeResult {
        calls.push(format!("speak {recv} {}", args.positional.len()));
        Ok(Value::str("bork"))
    }

    fn greeting_twice(recv: Value, _: CallArgs, calls: &mut Calls) -> DogeResult {
        calls.push(format!("greeting_twice {recv}"));
        Ok(Value::None)
    }

    fn greeting_once(recv: Value, _: CallArgs, calls: &mut Calls) -> DogeResult {
        calls.push(format!("greeting_once {recv}"));
        Ok(Value::None)
    }

    fn adder(f: &FunctionData, args: CallArgs, calls: &mut Calls) -> DogeResult {
        calls.push(format!("{} {}", f.name, args.positional.len()));
        Ok(Value::int(3))
    }

    static TABLES: Dispatch<Calls> = Dispatch {
        lineage: &[],
        classes: &[
            &[
                Method::new("greeting_once", greeting_once),
                Method::new("greeting_twice", greeting_twice),
                Method::new("speak", speak),
            ],
            &[],
        ],
        functions: &[(2, adder), (7, adder)],
    };

    #[test]
    fn dispatch_finds_methods_by_name_including_long_shared_prefixes() {
        assert!(TABLES.has_method(0, "speak"));
        assert!(TABLES.has_method(0, "greeting_once"));
        assert!(!TABLES.has_method(0, "speaks"));
        assert!(!TABLES.has_method(0, "greeting"));
        assert!(!TABLES.has_method(1, "speak"));
        assert!(!TABLES.has_method(9, "speak"));
        let mut calls = Calls::new();
        let shibe = Value::object(0, "Shibe");
        TABLES
            .call_method(shibe.clone(), "greeting_once", vec![].into(), &mut calls)
            .unwrap();
        TABLES
            .call_method(shibe, "speak", vec![Value::int(1)].into(), &mut calls)
            .unwrap();
        assert_eq!(calls, ["greeting_once <Shibe>", "speak <Shibe> 1"]);
    }

    #[test]
    fn dispatch_reports_a_missing_method_and_routes_other_receivers() {
        let mut calls = Calls::new();
        let err = TABLES
            .call_method(Value::object(1, "Cat"), "speak", vec![].into(), &mut calls)
            .unwrap_err();
        assert_eq!(err.message, "a Cat has no method speak");
        let err = TABLES
            .call_method(Value::int(1), "speak", vec![].into(), &mut calls)
            .unwrap_err();
        assert_eq!(err.message, "an Int has no methods");
        let xs = Value::list(vec![Value::int(1)]);
        TABLES
            .call_method(xs.clone(), "append", vec![Value::int(2)].into(), &mut calls)
            .unwrap();
        assert_eq!(xs.to_string(), "[1, 2]");
        assert!(calls.is_empty());
    }

    #[test]
    fn dispatch_calls_values_by_fn_id_and_bound_methods_by_name() {
        let mut calls = Calls::new();
        let f = Value::function(7, "add", vec![]);
        let got = TABLES
            .call_value(f, vec![Value::int(1)].into(), &mut calls)
            .unwrap();
        assert!(crate::values_equal(&got, &Value::int(3)));
        let bound = Value::bound_method(Value::object(0, "Shibe"), "speak");
        TABLES.call_value(bound, vec![].into(), &mut calls).unwrap();
        assert_eq!(calls, ["add 1", "speak <Shibe> 0"]);
        let unknown = Value::function(3, "ghost", vec![]);
        let err = TABLES
            .call_value(unknown, vec![].into(), &mut calls)
            .unwrap_err();
        assert_eq!(err.message, "very confuse. much function.");
        let err = TABLES
            .call_value(Value::int(1), vec![].into(), &mut calls)
            .unwrap_err();
        assert_eq!(err.message, "cannot call an Int: it is not a function");
    }

    static WIDE: Dispatch<Calls> = Dispatch {
        lineage: &[],
        classes: &[&[
            Method::new("a", speak),
            Method::new("b", speak),
            Method::new("c", speak),
            Method::new("d", speak),
            Method::new("e", speak),
            Method::new("f", speak),
            Method::new("g", speak),
            Method::new("greeting_once", greeting_once),
            Method::new("greeting_twice", greeting_twice),
            Method::new("h", speak),
            Method::new("i", speak),
            Method::new("j", speak),
            Method::new("k", speak),
            Method::new("speak", speak),
        ]],
        functions: &[],
    };

    #[test]
    fn a_wide_table_finds_every_method_and_nothing_else() {
        for name in [
            "a",
            "g",
            "h",
            "k",
            "speak",
            "greeting_once",
            "greeting_twice",
        ] {
            assert!(WIDE.has_method(0, name), "{name}");
        }
        for name in ["", "aa", "greeting", "greeting_thrice", "z"] {
            assert!(!WIDE.has_method(0, name), "{name}");
        }
        let mut calls = Calls::new();
        let shibe = Value::object(0, "Shibe");
        WIDE.call_method(shibe, "greeting_twice", vec![].into(), &mut calls)
            .unwrap();
        assert_eq!(calls, ["greeting_twice <Shibe>"]);
    }

    #[test]
    fn name_keys_follow_name_order() {
        let mut names = [
            "a",
            "ab",
            "abcdefgh",
            "abcdefghi",
            "abcdefgi",
            "b",
            "init",
            "speak",
        ];
        names.sort_unstable();
        let keys: Vec<u64> = names.iter().map(|name| name_key(name)).collect();
        assert!(keys.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(name_key("abcdefgh"), name_key("abcdefghi"));
    }
}
