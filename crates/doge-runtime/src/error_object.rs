//! An `Error` object: an instance of the built-in class `Error`, of a built-in
//! error kind, or of a class inheriting one. What its built-in attributes read,
//! `Error.init`, raising one with `bonk`, and the object `oh no` binds.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use crate::error::{DogeError, DogeResult, ErrorDetail, ErrorKind, Frame, Instance};
use crate::functions::Engine;
use crate::report::SourceMap;
use crate::value::{ObjectData, Shared, Value};

/// The attributes doge keeps on every `Error`, which no program may assign.
pub const ERROR_ATTRIBUTES: [&str; 5] = ["type", "message", "file", "line", "hint"];

/// What an `Error` object's built-in attributes read.
#[derive(Debug, Clone)]
pub struct ErrorState {
    /// The nearest built-in class in the object's ancestry.
    pub kind: ErrorKind,
    pub message: Rc<str>,
    /// Where it was first raised: unset until a `bonk` raises it.
    pub file: Option<Rc<str>>,
    pub line: Option<u32>,
    /// The fix hint and the call stack of its latest raise, which a re-raise keeps.
    pub hint: Option<Cow<'static, str>>,
    pub trace: Vec<Frame>,
}

/// A new instance of the class `class_id`, whose nearest built-in class is
/// `kind`. Its message is the class name until `Error.init` sets one.
pub fn error_object(class_id: u32, class_name: &str, kind: ErrorKind) -> Value {
    let class_name: Rc<str> = Rc::from(class_name);
    Value::Object(Shared::new(ObjectData {
        class_id,
        class_name: class_name.clone(),
        fields: HashMap::new(),
        error: Some(Box::new(ErrorState {
            kind,
            message: class_name,
            file: None,
            line: None,
            hint: None,
            trace: Vec::new(),
        })),
    }))
}

/// `Error.init(message)`: the message is `message`'s display form, or the class
/// name when it is `none`.
pub fn error_init(recv: &Value, message: &Value, engine: &mut dyn Engine) -> DogeResult {
    let text: Option<Rc<str>> = match message {
        Value::None => None,
        other => Some(Rc::from(crate::display::display(other, engine)?)),
    };
    if let Value::Object(object) = recv {
        let mut data = object.borrow_mut();
        let class_name = data.class_name.clone();
        if let Some(state) = data.error.as_mut() {
            state.message = text.unwrap_or(class_name);
            return Ok(Value::None);
        }
    }
    Err(DogeError::type_error(format!(
        "Error.init sets up an Error, got {}",
        recv.describe()
    )))
}

/// The error `bonk value` raises. An `Error` object raises itself, keeping the
/// hint and stack of an earlier raise, to which the `bonk` adds its own site;
/// a class value is a catchable `TypeError`, as `bonk Class` is a compile error;
/// any other value raises a `Bonk` whose message is what `bark` would print. An
/// object's `show` hook gives the message either way, and a hook that fails
/// raises its own error instead.
pub fn bonk_error(value: &Value, engine: &mut dyn Engine) -> DogeError {
    if let Value::Class(class) = value {
        let name = &class.name;
        return DogeError::type_error(format!(
            "bonk raises an error value, and {name} is the class itself"
        ))
        .with_hint(format!("build one: bonk {name}(…)"));
    }
    let shown = match crate::hooks::shown(value, engine) {
        Some(Ok(text)) => Some(text),
        Some(Err(err)) => return err,
        None => None,
    };
    if let Value::Object(object) = value {
        if let Some(state) = &object.borrow().error {
            let message = shown.unwrap_or_else(|| state.message.to_string());
            return DogeError::new(state.kind, message).with_detail(ErrorDetail {
                hint: state.hint.clone(),
                trace: state.trace.clone(),
                instance: Some(Instance(object.clone())),
            });
        }
    }
    DogeError::new(ErrorKind::Bonk, shown.unwrap_or_else(|| value.to_string()))
}

/// The object `oh no err!` binds: the `Error` object that was raised, or a new
/// instance of a built-in error's class. Its `file` and `line` are where it was
/// first raised, the first frame of its stack.
pub fn error_value<S: SourceMap + ?Sized>(err: &DogeError, sources: &S) -> Value {
    let site = err
        .trace()
        .first()
        .map(|frame| (Rc::from(sources.path(frame.file)), frame.line));
    let hint = err.detail().and_then(|detail| detail.hint.clone());
    let trace = err.trace().to_vec();
    if let Some(instance) = err.instance() {
        if let Some(state) = instance.0.borrow_mut().error.as_mut() {
            if state.file.is_none() {
                state.file = site.as_ref().map(|(file, _)| Rc::clone(file));
                state.line = site.map(|(_, line)| line);
            }
            state.hint = hint;
            state.trace = trace;
        }
        return Value::Object(instance.0.clone());
    }
    let kind = err.kind;
    Value::Object(Shared::new(ObjectData {
        class_id: kind.class_id(),
        class_name: Rc::from(kind.as_str()),
        fields: HashMap::new(),
        error: Some(Box::new(ErrorState {
            kind,
            message: Rc::from(err.message.as_str()),
            file: site.as_ref().map(|(file, _)| Rc::clone(file)),
            line: site.map(|(_, line)| line),
            hint,
            trace,
        })),
    }))
}

/// A built-in attribute of an `Error` object, or `None` for any other name.
pub(crate) fn error_attribute(data: &ObjectData, name: &str) -> Option<Value> {
    let state = data.error.as_ref()?;
    Some(match name {
        "type" => Value::str(&*data.class_name),
        "message" => Value::str(&*state.message),
        "file" => state.file.as_deref().map_or(Value::None, Value::str),
        "line" => state.line.map_or(Value::None, Value::int),
        "hint" => state.hint.as_deref().map_or(Value::None, Value::str),
        _ => return None,
    })
}

/// Assigning a built-in attribute of an `Error` object is a catchable
/// `AttrError`.
pub(crate) fn readonly_attribute(data: &ObjectData, name: &str) -> Option<DogeError> {
    data.error.as_ref()?;
    ERROR_ATTRIBUTES.contains(&name).then(|| {
        DogeError::attr_error(format!(
            "{name} is set by doge on every Error and cannot be assigned"
        ))
        .with_hint("pick another field name, such as kind")
    })
}

/// An [`ErrorState`] on its way to another thread.
#[derive(Debug)]
pub struct PackedErrorState {
    kind: ErrorKind,
    message: String,
    file: Option<String>,
    line: Option<u32>,
    hint: Option<Cow<'static, str>>,
    trace: Vec<Frame>,
}

impl ErrorState {
    pub(crate) fn pack(&self) -> PackedErrorState {
        PackedErrorState {
            kind: self.kind,
            message: self.message.to_string(),
            file: self.file.as_deref().map(str::to_string),
            line: self.line,
            hint: self.hint.clone(),
            trace: self.trace.clone(),
        }
    }
}

impl PackedErrorState {
    pub(crate) fn unpack(self) -> ErrorState {
        ErrorState {
            kind: self.kind,
            message: Rc::from(self.message),
            file: self.file.map(Rc::from),
            line: self.line,
            hint: self.hint,
            trace: self.trace,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::site;

    const SOURCES: &[(&str, &[&str])] = &[("main.doge", &[]), ("raise.doge", &[])];

    fn raised_at(err: DogeError, file: u32, line: u32) -> DogeError {
        err.at(site(file, line, 1, line, 2, ""))
    }

    fn attribute(value: &Value, name: &str) -> Value {
        let Value::Object(object) = value else {
            panic!("expected an Error object");
        };
        let found = error_attribute(&object.borrow(), name);
        found.expect("a built-in attribute")
    }

    fn text(value: Value) -> String {
        match value {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    #[test]
    fn bonk_of_a_plain_value_raises_a_bonk_with_its_barked_form() {
        assert_eq!(
            bonk_error(&Value::int(5), &mut crate::functions::NoProgram).message,
            "5"
        );
        assert_eq!(
            bonk_error(&Value::str("much fail"), &mut crate::functions::NoProgram).message,
            "much fail"
        );
        assert_eq!(
            bonk_error(&Value::int(5), &mut crate::functions::NoProgram).kind,
            ErrorKind::Bonk
        );
        assert_eq!(
            bonk_error(
                &Value::object(20, "Plain"),
                &mut crate::functions::NoProgram
            )
            .kind,
            ErrorKind::Bonk
        );
    }

    #[test]
    fn a_caught_builtin_error_is_an_object_of_its_kind() {
        let raised = raised_at(DogeError::type_error("nope"), 1, 2);
        let caught = error_value(&raised.at(site(0, 9, 1, 9, 2, "")), SOURCES);
        let Value::Object(object) = &caught else {
            panic!("expected an object");
        };
        assert_eq!(object.borrow().class_id, ErrorKind::TypeError.class_id());
        assert_eq!(text(attribute(&caught, "type")), "TypeError");
        assert_eq!(text(attribute(&caught, "message")), "nope");
        assert_eq!(text(attribute(&caught, "file")), "raise.doge");
        assert!(crate::values_equal(
            &attribute(&caught, "line"),
            &Value::int(2)
        ));
        assert!(matches!(attribute(&caught, "hint"), Value::None));
    }

    #[test]
    fn re_bonking_a_caught_error_keeps_its_object_hint_and_stack() {
        let raised = raised_at(DogeError::key_error("no such key").with_hint("look"), 0, 7);
        let caught = error_value(&raised, SOURCES);
        assert_eq!(text(attribute(&caught, "hint")), "look");
        let re_raised = bonk_error(&caught, &mut crate::functions::NoProgram);
        assert_eq!(re_raised.kind, ErrorKind::KeyError);
        assert_eq!(re_raised.message, "no such key");
        assert_eq!(re_raised.hint(), Some("look"));
        assert_eq!(re_raised.trace(), raised.trace());
        let again = error_value(&re_raised, SOURCES);
        assert!(crate::values_equal(&again, &caught));
    }

    #[test]
    fn a_user_error_is_raised_as_itself_and_located_at_its_first_bonk() {
        let made = error_object(20, "DogMissing", ErrorKind::KeyError);
        assert!(matches!(attribute(&made, "file"), Value::None));
        assert!(matches!(attribute(&made, "line"), Value::None));
        assert_eq!(text(attribute(&made, "message")), "DogMissing");
        error_init(
            &made,
            &Value::str("no dog named walter"),
            &mut crate::functions::NoProgram,
        )
        .unwrap();
        let raised = raised_at(bonk_error(&made, &mut crate::functions::NoProgram), 1, 3);
        assert_eq!(raised.kind, ErrorKind::KeyError);
        assert_eq!(raised.type_name(), "DogMissing");
        let caught = error_value(&raised, SOURCES);
        assert!(crate::values_equal(&caught, &made));
        assert_eq!(text(attribute(&made, "type")), "DogMissing");
        assert_eq!(text(attribute(&made, "message")), "no dog named walter");
        assert_eq!(text(attribute(&made, "file")), "raise.doge");
        let moved = raised_at(bonk_error(&caught, &mut crate::functions::NoProgram), 0, 8);
        error_value(&moved, SOURCES);
        assert_eq!(text(attribute(&made, "file")), "raise.doge");
    }

    #[test]
    fn init_without_a_message_keeps_the_class_name() {
        let made = error_object(20, "Timeout", ErrorKind::Error);
        error_init(&made, &Value::None, &mut crate::functions::NoProgram).unwrap();
        assert_eq!(text(attribute(&made, "message")), "Timeout");
        error_init(&made, &Value::int(42), &mut crate::functions::NoProgram).unwrap();
        assert_eq!(text(attribute(&made, "message")), "42");
        let err = error_init(
            &Value::object(20, "Plain"),
            &Value::None,
            &mut crate::functions::NoProgram,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    #[test]
    fn built_in_attributes_are_read_only() {
        let made = error_object(20, "Timeout", ErrorKind::Error);
        let Value::Object(object) = &made else {
            panic!("expected an object");
        };
        for name in ERROR_ATTRIBUTES {
            let err = readonly_attribute(&object.borrow(), name).expect("read-only");
            assert_eq!(err.kind, ErrorKind::AttrError);
        }
        assert!(readonly_attribute(&object.borrow(), "kind").is_none());
        assert!(error_attribute(&object.borrow(), "kind").is_none());
    }
}
