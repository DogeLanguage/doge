use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use crate::error_object::ErrorState;
use crate::ordered_map::{KeySet, OrderedMap};
use crate::pack::{BowlHandle, Packed, PackedError};

mod decimal;
mod int;
pub(crate) mod int_text;
mod key;
mod range;
mod shared;
mod str;

pub(crate) use decimal::ten_to;
pub use decimal::Decimal;
pub use int::Int;
pub use key::Key;
pub use range::{Range, RangeIter};
pub use shared::{Contents, Shared};
pub use str::Str;

/// A shared, mutable binding cell. Closures capture enclosing variables by
/// sharing these: a `such`/param captured by a nested function becomes a `Cell`,
/// so a reassignment on either side is visible to the other.
pub type Cell = Rc<RefCell<Value>>;

#[derive(Clone)]
pub enum Value {
    /// Arbitrary precision: a result that outgrows the machine word keeps more
    /// digits instead of overflowing.
    Int(Int),
    Float(f64),
    /// An exact base-10 decimal from `dec(...)`: digits × 10^-scale, so
    /// `dec("0.1") + dec("0.2")` is exactly `dec("0.3")`. It mixes with `Int`
    /// (both exact) but not with `Float`: a `Float`/`Decimal` arithmetic mix is a
    /// catchable `TypeError`.
    Decimal(Rc<Decimal>),
    Str(Str),
    /// Immutable binary data. Where `Str` indexing and `len` count characters,
    /// `Bytes` counts bytes: `bytes[i]` is an `Int` 0-255.
    Bytes(Rc<[u8]>),
    Bool(bool),
    None,
    List(Shared<Vec<Value>>),
    Dict(Shared<OrderedMap>),
    /// Unordered in meaning (`==` ignores order) but insertion-ordered in
    /// iteration and printing, so output is deterministic.
    Set(Shared<KeySet>),
    /// `range(...)`: Ints made on demand, never stored.
    Range(Rc<Range>),
    Object(Shared<ObjectData>),
    Function(Rc<FunctionData>),
    /// A class name used as a value: calling it constructs an instance. It carries
    /// the same [`FunctionData`] a function does (its `fn_id` is the constructor's
    /// arm) so the indirect call path needs no special case, but it prints as
    /// `<class Name>` and has type `Class`.
    Class(Rc<FunctionData>),
    /// `such f = a.speak`: calling `f(...)` dispatches exactly as `a.speak(...)`.
    /// It is name-based and carries no `fn_id`, so both engines route it back
    /// through their method dispatch.
    BoundMethod(Rc<BoundMethodData>),
    /// A `howl` socket. Opaque (no methods or fields), compared by `Rc` identity,
    /// and closed automatically when the last reference is dropped.
    Socket(Rc<SocketData>),
    /// A function running on its own OS thread, spawned by `pack.zoom` and
    /// awaited with `pack.fetch`. Opaque, compared by identity, and cannot be sent
    /// to another pup.
    Pup(Rc<PupData>),
    /// An unbounded channel from `pack.bowl`. Unlike every other value, a bowl is
    /// shared, not copied, when it crosses a pup boundary. Opaque and compared by
    /// identity.
    Bowl(Rc<BowlData>),
}

#[derive(Debug)]
pub struct SocketData {
    pub state: RefCell<SocketState>,
}

/// `Conn::buf` holds bytes read past a line boundary, kept for the next read.
/// Every `howl` operation on a `Closed` socket is a catchable `IOError`.
#[derive(Debug)]
pub enum SocketState {
    Listener(TcpListener),
    Conn { stream: TcpStream, buf: Vec<u8> },
    Closed,
}

/// Once fetched the state is [`PupState::Fetched`], and a second fetch is a
/// catchable error.
#[derive(Debug)]
pub struct PupData {
    pub state: RefCell<PupState>,
}

#[derive(Debug)]
pub enum PupState {
    /// Where the pup's thread sends its result.
    Running(Receiver<Result<Packed, PackedError>>),
    Fetched,
}

#[derive(Debug)]
pub struct BowlData {
    pub handle: BowlHandle,
}

/// Two bound methods are equal only when they name the same method on the very
/// same instance (`a.speak == a.speak`, but not `b.speak`), List and Dict
/// receivers included.
#[derive(Debug)]
pub struct BoundMethodData {
    pub receiver: Value,
    pub method: Rc<str>,
}

/// `fn_id` keys the function's arm in the program's dispatch table. Two function
/// values are equal only when they share both the definition and the captured
/// cells.
#[derive(Debug)]
pub struct FunctionData {
    pub fn_id: u32,
    pub name: Rc<str>,
    pub captures: Vec<Cell>,
}

/// A `many Name:` instance. Fields appear the moment they are assigned. Two
/// instances are the same object only when they share this `Rc`.
#[derive(Debug)]
pub struct ObjectData {
    pub class_id: u32,
    pub class_name: Rc<str>,
    pub fields: HashMap<String, Value>,
    /// Set on an instance of `Error` or a class inheriting it: what its built-in
    /// attributes read.
    pub error: Option<Box<ErrorState>>,
}

impl Contents for ObjectData {
    fn drain_into(&mut self, out: &mut Vec<Value>) {
        out.extend(self.fields.drain().map(|(_, value)| value));
    }
}

impl Value {
    pub fn int(n: impl Into<Int>) -> Value {
        Value::Int(n.into())
    }

    /// Codegen emits this for an integer literal too large for an `i64` token.
    /// It only ever emits a valid digit run, so a parse failure is a compiler bug.
    #[expect(
        clippy::expect_used,
        reason = "codegen emits only digit runs it lexed as an integer literal"
    )]
    pub fn int_lit(digits: &str) -> Value {
        Value::int(
            int_text::parse_int_text(digits, 10)
                .expect("compiler bug: emitted an invalid integer literal"),
        )
    }

    pub fn decimal(d: Decimal) -> Value {
        Value::Decimal(Rc::new(d))
    }

    pub fn str(s: impl Into<Str>) -> Value {
        Value::Str(s.into())
    }

    pub fn bytes(b: impl AsRef<[u8]>) -> Value {
        Value::Bytes(Rc::from(b.as_ref()))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Shared::new(items))
    }

    pub fn dict(entries: OrderedMap) -> Value {
        Value::Dict(Shared::new(entries))
    }

    pub fn set(elements: KeySet) -> Value {
        Value::Set(Shared::new(elements))
    }

    pub fn range(range: Range) -> Value {
        Value::Range(Rc::new(range))
    }

    /// A fresh instance with no fields: the constructor fills them in with
    /// `attr_set`.
    pub fn object(class_id: u32, class_name: &str) -> Value {
        Value::Object(Shared::new(ObjectData {
            class_id,
            class_name: Rc::from(class_name),
            fields: HashMap::new(),
            error: None,
        }))
    }

    pub fn function(fn_id: u32, name: &str, captures: Vec<Cell>) -> Value {
        Value::Function(Rc::new(FunctionData {
            fn_id,
            name: Rc::from(name),
            captures,
        }))
    }

    /// `receiver` is any value method dispatch accepts: a `many` instance, or a
    /// List/Dict for its collection methods.
    pub fn bound_method(receiver: Value, method: &str) -> Value {
        Value::BoundMethod(Rc::new(BoundMethodData {
            receiver,
            method: Rc::from(method),
        }))
    }

    pub fn socket(state: SocketState) -> Value {
        Value::Socket(Rc::new(SocketData {
            state: RefCell::new(state),
        }))
    }

    pub fn pup(result: Receiver<Result<Packed, PackedError>>) -> Value {
        Value::Pup(Rc::new(PupData {
            state: RefCell::new(PupState::Running(result)),
        }))
    }

    pub fn bowl(handle: BowlHandle) -> Value {
        Value::Bowl(Rc::new(BowlData { handle }))
    }

    /// A class captures nothing (calling it always builds a fresh instance), so
    /// two values for the same class compare equal.
    pub fn class(fn_id: u32, name: &str) -> Value {
        Value::Class(Rc::new(FunctionData {
            fn_id,
            name: Rc::from(name),
            captures: Vec::new(),
        }))
    }

    /// A Dict literal. A key that is not a key type is a catchable `TypeError`;
    /// when a key repeats, the last entry wins.
    pub fn dict_from_pairs(pairs: Vec<(Value, Value)>) -> crate::error::DogeResult {
        let mut entries = OrderedMap::new();
        for (key, value) in pairs {
            entries.insert(Key::of(&key)?, value);
        }
        Ok(Value::dict(entries))
    }

    /// A Set literal or `set(...)`. An element that is not a key type is a
    /// catchable `TypeError`; a repeated element is kept once, where it first
    /// appeared.
    pub fn set_from_items(items: Vec<Value>) -> crate::error::DogeResult {
        let mut elements = KeySet::new();
        for item in items {
            elements.insert(Key::of(&item)?, ());
        }
        Ok(Value::set(elements))
    }

    /// Zero, empty Str/Bytes/List/Dict/Set/Range, `none` and `false` are falsy; everything
    /// else is truthy.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Int(n) => !n.is_zero(),
            Value::Float(f) => *f != 0.0,
            Value::Decimal(d) => !d.is_zero(),
            Value::Str(s) => !s.is_empty(),
            Value::Bytes(b) => !b.is_empty(),
            Value::Bool(b) => *b,
            Value::None => false,
            Value::List(items) => !items.borrow().is_empty(),
            Value::Dict(entries) => !entries.borrow().is_empty(),
            Value::Set(elements) => !elements.borrow().is_empty(),
            Value::Range(range) => !range.is_empty(),
            Value::Object(_) => true,
            Value::Function(_) => true,
            Value::Class(_) => true,
            Value::BoundMethod(_) => true,
            Value::Socket(_) => true,
            Value::Pup(_) => true,
            Value::Bowl(_) => true,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Decimal(_) => "Decimal",
            Value::Str(_) => "Str",
            Value::Bytes(_) => "Bytes",
            Value::Bool(_) => "Bool",
            Value::None => "None",
            Value::List(_) => "List",
            Value::Dict(_) => "Dict",
            Value::Set(_) => "Set",
            Value::Range(_) => "Range",
            Value::Object(_) => "Object",
            Value::Function(_) => "Function",
            Value::Class(_) => "Class",
            Value::BoundMethod(_) => "Method",
            Value::Socket(_) => "Socket",
            Value::Pup(_) => "Pup",
            Value::Bowl(_) => "Bowl",
        }
    }

    /// The type name with its article (`"a Str"`, `"an Int"`), so every
    /// diagnostic reads the same.
    /// An object is described by its class (`"an Ostrich"`), never as "an
    /// Object".
    pub fn describe(&self) -> String {
        match self {
            Value::Object(o) => with_article(&o.borrow().class_name),
            other => with_article(other.type_name()),
        }
    }
}

/// `name` after `a` or `an`, as it is spoken.
pub(crate) fn with_article(name: &str) -> String {
    let article = match name.chars().next() {
        Some('A' | 'E' | 'I' | 'O' | 'U' | 'a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    };
    format!("{article} {name}")
}

/// `[1, <itself>]`, for tests of values that contain themselves.
#[cfg(test)]
pub(crate) fn self_containing_list() -> Value {
    let xs = Value::list(vec![Value::int(1)]);
    if let Value::List(items) = &xs {
        items.borrow_mut().push(xs.clone());
    }
    xs
}

/// The type and the display form: it never recurses, so a value that contains
/// itself debug-prints too.
impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Str(s) => write!(f, "Str({s:?})"),
            other => write!(f, "{}({other})", other.type_name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every List slot, variable, and argument holds one, so it stays three words.
    #[test]
    fn a_value_is_three_words() {
        assert_eq!(
            std::mem::size_of::<Value>(),
            3 * std::mem::size_of::<usize>()
        );
    }

    #[test]
    fn truthiness_follows_python() {
        assert!(!Value::int(0).truthy());
        assert!(Value::int(1).truthy());
        assert!(!Value::Float(0.0).truthy());
        assert!(Value::Float(0.1).truthy());
        assert!(!Value::decimal(Decimal::from(0)).truthy());
        assert!(Value::decimal(Decimal::from(1)).truthy());
        assert!(!Value::str("").truthy());
        assert!(Value::str("dog").truthy());
        assert!(!Value::Bool(false).truthy());
        assert!(Value::Bool(true).truthy());
        assert!(!Value::None.truthy());
        assert!(!Value::list(vec![]).truthy());
        assert!(Value::list(vec![Value::int(1)]).truthy());
        assert!(!Value::dict(OrderedMap::new()).truthy());
        assert!(Value::object(0, "Shibe").truthy());
        assert!(Value::function(0, "greet", vec![]).truthy());
    }

    #[test]
    fn type_names_match_design() {
        assert_eq!(Value::int(1).type_name(), "Int");
        assert_eq!(Value::Float(1.0).type_name(), "Float");
        assert_eq!(Value::decimal(Decimal::from(1)).type_name(), "Decimal");
        assert_eq!(Value::str("x").type_name(), "Str");
        assert_eq!(Value::Bool(true).type_name(), "Bool");
        assert_eq!(Value::None.type_name(), "None");
        assert_eq!(Value::list(vec![]).type_name(), "List");
        assert_eq!(Value::dict(OrderedMap::new()).type_name(), "Dict");
        assert_eq!(Value::object(0, "Shibe").type_name(), "Object");
        assert_eq!(Value::function(0, "greet", vec![]).type_name(), "Function");
    }

    #[test]
    fn describe_uses_the_right_article() {
        assert_eq!(Value::int(1).describe(), "an Int");
        assert_eq!(Value::str("x").describe(), "a Str");
        assert_eq!(Value::None.describe(), "a None");
    }

    #[test]
    fn dict_from_pairs_last_duplicate_wins() {
        let d = Value::dict_from_pairs(vec![
            (Value::str("k"), Value::int(1)),
            (Value::str("k"), Value::int(2)),
        ])
        .unwrap();
        match d {
            Value::Dict(entries) => {
                let entries = entries.borrow();
                assert_eq!(entries.len(), 1);
                match entries.get_str("k") {
                    Some(Value::Int(n)) => assert_eq!(n, &Int::from(2)),
                    _ => panic!("expected Int 2"),
                }
            }
            _ => panic!("expected a dict"),
        }
    }

    #[test]
    fn dict_from_pairs_takes_every_key_type_but_no_other() {
        let keys = [
            Value::int(1),
            Value::Bool(true),
            Value::None,
            Value::str("1"),
        ];
        let pairs = keys.iter().map(|k| (k.clone(), Value::int(0))).collect();
        assert_eq!(
            Value::dict_from_pairs(pairs).unwrap().to_string(),
            "{1: 0, true: 0, none: 0, \"1\": 0}"
        );
        let err = Value::dict_from_pairs(vec![(Value::Float(1.0), Value::int(2))]).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::TypeError);
    }

    #[test]
    fn set_from_items_keeps_the_first_of_each() {
        let items = vec![Value::int(3), Value::int(1), Value::int(3)];
        assert_eq!(Value::set_from_items(items).unwrap().to_string(), "{3, 1}");
        assert_eq!(
            Value::set_from_items(Vec::new()).unwrap().to_string(),
            "set()"
        );
        assert!(!Value::set_from_items(Vec::new()).unwrap().truthy());
    }

    #[test]
    fn str_constructor_shares_via_rc() {
        let a = Value::str("kabosu");
        let b = a.clone();
        match (&a, &b) {
            (Value::Str(x), Value::Str(y)) => assert!(x.ptr_eq(y)),
            _ => panic!("expected two Str values"),
        }
    }
}
