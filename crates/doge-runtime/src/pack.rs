//! A `Value` is `Rc`-based and cannot move to another thread, so [`pack_value`]
//! deep-copies it into a `Send` [`Packed`] tree and the other side rebuilds it
//! with [`unpack_packed`]. Copying at the boundary is the whole memory model: each
//! pup is its own single-threaded world, so no two threads share a mutable cell
//! and no locks or `unsafe` are needed.
//!
//! Exceptions: a bowl is shared, not copied (both sides get a [`BowlHandle`] to
//! the same channel); a socket moves in [`PackMode::Transfer`] positions and
//! arrives closed in [`PackMode::Snapshot`] positions; a pup cannot cross at all.

use std::borrow::Cow;
use std::rc::Rc;

use bigdecimal::BigDecimal;
use num_bigint::BigInt;

use crate::error::{DogeError, DogeResult, ErrorDetail, ErrorKind, Frame, Instance};
use crate::error_object::PackedErrorState;
use crate::ordered_map::{KeySet, OrderedMap};
use crate::value::{Key, ObjectData, Range, Shared, SocketData, SocketState, Value};

/// Turns a self-referential value into a catchable error instead of unbounded
/// recursion. Far below the call recursion limit because packing may run on the
/// ordinary main-thread stack (whoever calls `pack.zoom`), not the large pup stack.
const PACK_DEPTH_LIMIT: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PackMode {
    /// A `zoom` argument or `drop` payload: a socket moves, and the original
    /// handle is replaced with a closed one.
    Transfer,
    /// The globals snapshot or a closure's captures: the sender keeps its socket
    /// and the pup receives a closed one.
    Snapshot,
}

#[derive(Debug)]
pub enum Packed {
    Int(BigInt),
    Float(f64),
    Decimal(BigDecimal),
    Str(String),
    Bytes(Vec<u8>),
    Bool(bool),
    None,
    List(Vec<Packed>),
    Dict(Vec<(PackedKey, Packed)>),
    Set(Vec<PackedKey>),
    Range(Range),
    Object {
        class_id: u32,
        class_name: String,
        fields: Vec<(String, Packed)>,
        error: Option<Box<PackedErrorState>>,
    },
    Function {
        fn_id: u32,
        name: String,
        captures: Vec<Packed>,
    },
    Class {
        fn_id: u32,
        name: String,
    },
    BoundMethod {
        receiver: Box<Packed>,
        method: String,
    },
    Socket(SocketState),
    Bowl(BowlHandle),
}

/// A Dict key or Set element on its way to another thread.
#[derive(Debug)]
pub enum PackedKey {
    Int(BigInt),
    Str(String),
    Bool(bool),
    None,
}

impl PackedKey {
    fn pack(key: &Key) -> PackedKey {
        match key {
            Key::Int(n) => PackedKey::Int(n.to_bigint()),
            Key::Str(s) => PackedKey::Str(s.to_string()),
            Key::Bool(b) => PackedKey::Bool(*b),
            Key::None => PackedKey::None,
        }
    }

    fn unpack(self) -> Key {
        match self {
            PackedKey::Int(n) => Key::Int(n.into()),
            PackedKey::Str(s) => Key::from(s),
            PackedKey::Bool(b) => Key::Bool(b),
            PackedKey::None => Key::None,
        }
    }
}

pub use crate::stdlib::pack::BowlHandle;

/// A [`DogeError`] travelling back from a pup. It keeps the pup's stack, so the
/// fetching side reports and catches the original raise site, and the `Error`
/// object raised, deep-copied like any value.
#[derive(Debug)]
pub struct PackedError {
    kind: ErrorKind,
    message: String,
    hint: Option<Cow<'static, str>>,
    trace: Vec<Frame>,
    instance: Option<Box<Packed>>,
}

impl PackedError {
    pub fn from_error(err: DogeError) -> PackedError {
        let detail = err.detail();
        PackedError {
            kind: err.kind,
            hint: detail.and_then(|detail| detail.hint.clone()),
            trace: err.trace().to_vec(),
            instance: err.instance().and_then(|instance| {
                let object = Value::Object(instance.0.clone());
                pack_value(&object, PackMode::Transfer).ok().map(Box::new)
            }),
            message: err.message,
        }
    }

    pub fn into_error(self) -> DogeError {
        let instance = self
            .instance
            .and_then(|packed| match unpack_packed(*packed) {
                Value::Object(object) => Some(Instance(object)),
                _ => None,
            });
        DogeError::new(self.kind, self.message).with_detail(ErrorDetail {
            hint: self.hint,
            trace: self.trace,
            instance,
        })
    }
}

/// The generated trampoline a pup runs: (globals snapshot, callee, arguments).
/// A plain `fn` pointer, so it is `Send`.
pub type PupEntry = fn(Vec<Option<Packed>>, Packed, Vec<Packed>) -> Result<Packed, PackedError>;

/// A `Pup` is a catchable `TypeError`; a structure nested too deep (as a
/// self-referential value is) is a catchable `ValueError`. `mode` only affects
/// sockets.
pub fn pack_value(value: &Value, mode: PackMode) -> DogeResult<Packed> {
    pack_at(value, mode, 0)
}

fn pack_at(value: &Value, mode: PackMode, depth: usize) -> DogeResult<Packed> {
    if depth >= PACK_DEPTH_LIMIT {
        return Err(DogeError::value_error(
            "cannot send a value nested that deeply (or referring to itself) to a pup",
        ));
    }
    let next = depth.saturating_add(1);
    Ok(match value {
        Value::Int(n) => Packed::Int(n.to_bigint()),
        Value::Float(f) => Packed::Float(*f),
        Value::Decimal(d) => Packed::Decimal(BigDecimal::clone(d)),
        Value::Str(s) => Packed::Str(s.to_string()),
        Value::Bytes(b) => Packed::Bytes(b.to_vec()),
        Value::Bool(b) => Packed::Bool(*b),
        Value::None => Packed::None,
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.borrow().len());
            for item in items.borrow().iter() {
                out.push(pack_at(item, mode, next)?);
            }
            Packed::List(out)
        }
        Value::Dict(entries) => {
            let entries = entries.borrow();
            let mut out = Vec::with_capacity(entries.len());
            for (key, val) in entries.iter() {
                out.push((PackedKey::pack(key), pack_at(val, mode, next)?));
            }
            Packed::Dict(out)
        }
        Value::Set(elements) => {
            Packed::Set(elements.borrow().keys().map(PackedKey::pack).collect())
        }
        Value::Range(range) => Packed::Range(**range),
        Value::Object(obj) => {
            let obj = obj.borrow();
            let mut fields = Vec::with_capacity(obj.fields.len());
            for (name, val) in obj.fields.iter() {
                fields.push((name.clone(), pack_at(val, mode, next)?));
            }
            Packed::Object {
                class_id: obj.class_id,
                class_name: obj.class_name.to_string(),
                fields,
                error: obj.error.as_ref().map(|state| Box::new(state.pack())),
            }
        }
        Value::Function(func) => {
            let mut captures = Vec::with_capacity(func.captures.len());
            for cell in func.captures.iter() {
                captures.push(pack_at(&cell.borrow(), mode, next)?);
            }
            Packed::Function {
                fn_id: func.fn_id,
                name: func.name.to_string(),
                captures,
            }
        }
        Value::Class(class) => Packed::Class {
            fn_id: class.fn_id,
            name: class.name.to_string(),
        },
        Value::BoundMethod(method) => Packed::BoundMethod {
            receiver: Box::new(pack_at(&method.receiver, mode, next)?),
            method: method.method.to_string(),
        },
        Value::Socket(socket) => Packed::Socket(pack_socket(socket, mode)),
        Value::Bowl(bowl) => Packed::Bowl(bowl.handle.clone()),
        Value::Pup(_) => {
            return Err(DogeError::type_error("cannot send a Pup to another pup"));
        }
    })
}

fn pack_socket(socket: &Rc<SocketData>, mode: PackMode) -> SocketState {
    match mode {
        PackMode::Transfer => socket.state.replace(SocketState::Closed),
        PackMode::Snapshot => SocketState::Closed,
    }
}

/// Builds brand-new `Rc`s and cells: no sharing survives the trip (bowls aside).
pub fn unpack_packed(packed: Packed) -> Value {
    match packed {
        Packed::Int(n) => Value::int(n),
        Packed::Float(f) => Value::Float(f),
        Packed::Decimal(d) => Value::decimal(d),
        Packed::Str(s) => Value::str(s),
        Packed::Bytes(b) => Value::bytes(b),
        Packed::Bool(b) => Value::Bool(b),
        Packed::None => Value::None,
        Packed::List(items) => Value::list(items.into_iter().map(unpack_packed).collect()),
        Packed::Dict(pairs) => {
            let mut entries = OrderedMap::new();
            for (key, val) in pairs {
                entries.insert(key.unpack(), unpack_packed(val));
            }
            Value::dict(entries)
        }
        Packed::Set(keys) => {
            let mut elements = KeySet::new();
            for key in keys {
                elements.insert(key.unpack(), ());
            }
            Value::set(elements)
        }
        Packed::Range(range) => Value::range(range),
        Packed::Object {
            class_id,
            class_name,
            fields,
            error,
        } => {
            let fields = fields
                .into_iter()
                .map(|(name, val)| (name, unpack_packed(val)))
                .collect();
            Value::Object(Shared::new(ObjectData {
                class_id,
                class_name: Rc::from(class_name.as_str()),
                fields,
                error: error.map(|state| Box::new(state.unpack())),
            }))
        }
        Packed::Function {
            fn_id,
            name,
            captures,
        } => {
            let cells = captures
                .into_iter()
                .map(|c| Rc::new(std::cell::RefCell::new(unpack_packed(c))))
                .collect();
            Value::function(fn_id, &name, cells)
        }
        Packed::Class { fn_id, name } => Value::class(fn_id, &name),
        Packed::BoundMethod { receiver, method } => {
            Value::bound_method(unpack_packed(*receiver), &method)
        }
        Packed::Socket(state) => Value::socket(state),
        Packed::Bowl(handle) => Value::bowl(handle.adopt()),
    }
}

/// In packing order; a global the snapshot did not copy stays unset.
pub fn unpack_globals(globals: Vec<Option<Packed>>) -> Vec<Option<Value>> {
    globals
        .into_iter()
        .map(|packed| packed.map(unpack_packed))
        .collect()
}

/// The return value is transferred: the pup is finishing, so a socket in it
/// moves home. A return value that cannot be packed becomes the fetched error.
pub fn finish_pup(result: DogeResult<Value>) -> Result<Packed, PackedError> {
    match result {
        Ok(value) => pack_value(&value, PackMode::Transfer).map_err(PackedError::from_error),
        Err(err) => Err(PackedError::from_error(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: &Value) -> Value {
        unpack_packed(pack_value(value, PackMode::Transfer).unwrap())
    }

    #[test]
    fn scalars_and_collections_survive_a_round_trip() {
        let mut map = OrderedMap::new();
        map.insert("k", Value::int(1));
        let value = Value::list(vec![
            Value::int(7),
            Value::Float(2.5),
            Value::decimal(bigdecimal::BigDecimal::from(3)),
            Value::str("wow"),
            Value::Bool(true),
            Value::None,
            Value::dict(map),
        ]);
        assert!(crate::values_equal(&value, &round_trip(&value)));
    }

    #[test]
    fn a_copy_shares_nothing_with_the_original() {
        let inner = Value::list(vec![Value::int(1)]);
        let copy = round_trip(&inner);
        if let Value::List(items) = &copy {
            items.borrow_mut().push(Value::int(2));
        }
        let Value::List(original) = &inner else {
            unreachable!()
        };
        assert_eq!(original.borrow().len(), 1);
    }

    #[test]
    fn a_pup_cannot_be_packed() {
        let err = pack_value(&fake_pup(), PackMode::Transfer).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    fn fake_pup() -> Value {
        let (_, result) = std::sync::mpsc::channel();
        Value::pup(result)
    }

    #[test]
    fn a_deeply_nested_value_is_a_catchable_error_not_a_hang() {
        // A generous stack, so the depth guard and not a stack overflow is what
        // stops the self-containing list.
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let list = Value::list(vec![]);
                if let Value::List(items) = &list {
                    items.borrow_mut().push(list.clone());
                }
                pack_value(&list, PackMode::Transfer).unwrap_err().kind
            })
            .unwrap();
        assert_eq!(handle.join().unwrap(), ErrorKind::ValueError);
    }

    #[test]
    fn transfer_moves_a_socket_but_snapshot_leaves_it_open() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds a loopback port");
        let socket = Value::socket(SocketState::Listener(listener));

        let _ = pack_value(&socket, PackMode::Snapshot).unwrap();
        let Value::Socket(handle) = &socket else {
            unreachable!()
        };
        assert!(
            matches!(&*handle.state.borrow(), SocketState::Listener(_)),
            "snapshot leaves the original open"
        );

        let _ = pack_value(&socket, PackMode::Transfer).unwrap();
        assert!(
            matches!(&*handle.state.borrow(), SocketState::Closed),
            "transfer closes the original"
        );
    }
}
