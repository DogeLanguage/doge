use crate::error::{DogeError, DogeResult};
use crate::error_object::{error_attribute, readonly_attribute};
use crate::value::{with_article, Value};

/// An `Error`'s built-in attributes come first. A missing field is a catchable
/// `AttrError`; reading a field off a non-object is a catchable `TypeError`.
pub fn attr_get(obj: &Value, name: &str) -> DogeResult {
    match obj {
        Value::Object(o) => {
            let data = o.borrow();
            if let Some(value) = error_attribute(&data, name) {
                return Ok(value);
            }
            data.fields.get(name).cloned().ok_or_else(|| {
                DogeError::attr_error(format!(
                    "{} has no field {name}",
                    with_article(&data.class_name)
                ))
            })
        }
        _ => {
            let err = DogeError::type_error(format!(
                "cannot read the field {name} of {}",
                obj.describe()
            ));
            Err(if crate::methods::has_builtin_method(obj, name) {
                err.with_hint(format!(
                    "{name} is a method: add the parentheses to call it, .{name}()"
                ))
            } else {
                err
            })
        }
    }
}

/// `such f = a.speak`: binds a method when there is no field of that name; a
/// field always wins. `class_has_method` must include inherited methods.
pub fn attr_get_or_bind(
    obj: &Value,
    name: &str,
    class_has_method: &dyn Fn(u32, &str) -> bool,
) -> DogeResult {
    attr_get_member(obj, name, class_has_method, &ClassConsts::NONE)
}

/// How an engine reads a class's constants: the class id a class value's
/// constructor `fn_id` belongs to, and the constant `name` (fixed by the read)
/// an instance of a class id reads, its own or an inherited one.
pub struct ClassConsts<'a> {
    pub class_of: &'a dyn Fn(u32) -> Option<u32>,
    pub read: &'a dyn Fn(u32) -> Option<DogeResult>,
}

impl ClassConsts<'_> {
    /// The tables of a program with no class constants.
    pub const NONE: ClassConsts<'static> = ClassConsts {
        class_of: &|_| None,
        read: &|_| None,
    };

    /// The constant a class value (`such c = Point`, then `c.ORIGIN`) offers.
    pub fn of_class(&self, class: &Value) -> Option<DogeResult> {
        match class {
            Value::Class(class) => (self.read)((self.class_of)(class.fn_id)?),
            _ => None,
        }
    }
}

/// What reading `obj.name` finds before a method: a class value's constant,
/// an `Error`'s attribute, a field, then the constant the object's class reads
/// (its own or an inherited one). `None` means `obj.name` is a method, if
/// anything. A call `obj.name(args)` calls this value when there is one, so a
/// call and a read of the same member agree.
pub fn member_value(obj: &Value, name: &str, consts: &ClassConsts) -> Option<DogeResult> {
    if let Some(value) = consts.of_class(obj) {
        return Some(value);
    }
    let Value::Object(o) = obj else {
        return None;
    };
    let data = o.borrow();
    if let Some(value) = error_attribute(&data, name) {
        return Some(Ok(value));
    }
    if let Some(value) = data.fields.get(name) {
        return Some(Ok(value.clone()));
    }
    let class_id = data.class_id;
    drop(data);
    (consts.read)(class_id)
}

/// [`attr_get_or_bind`] for a name some class has a constant of: the
/// [`member_value`], else a bound method. A class value reads its constant too.
pub fn attr_get_member(
    obj: &Value,
    name: &str,
    class_has_method: &dyn Fn(u32, &str) -> bool,
    consts: &ClassConsts,
) -> DogeResult {
    if let Some(value) = member_value(obj, name, consts) {
        return value;
    }
    match obj {
        Value::Object(o) => {
            let data = o.borrow();
            if class_has_method(data.class_id, name) {
                return Ok(Value::bound_method(obj.clone(), name));
            }
            Err(DogeError::attr_error(format!(
                "{} has no field or method {name}",
                with_article(&data.class_name)
            )))
        }
        Value::List(_) | Value::Dict(_) | Value::Set(_)
            if crate::methods::has_builtin_method(obj, name) =>
        {
            Ok(Value::bound_method(obj.clone(), name))
        }
        _ => attr_get(obj, name),
    }
}

/// A field appears the first time it is assigned; an `Error`'s built-in
/// attributes are read-only.
pub fn attr_set(obj: &Value, name: &str, value: Value) -> DogeResult<()> {
    match obj {
        Value::Object(o) => {
            let mut data = o.borrow_mut();
            if let Some(err) = readonly_attribute(&data, name) {
                return Err(err);
            }
            match data.fields.get_mut(name) {
                Some(slot) => *slot = value,
                None => {
                    data.fields.insert(name.to_string(), value);
                }
            }
            Ok(())
        }
        _ => Err(DogeError::type_error(format!(
            "cannot set the field {name} on {}",
            obj.describe()
        ))),
    }
}

/// [`attr_set`] for a name some class has a constant of: setting it on an
/// instance of such a class is a catchable `AttrError`.
pub fn attr_set_member(
    obj: &Value,
    name: &str,
    value: Value,
    class_has_const: &dyn Fn(u32, &str) -> bool,
) -> DogeResult<()> {
    if let Value::Object(o) = obj {
        let data = o.borrow();
        if class_has_const(data.class_id, name) {
            return Err(DogeError::attr_error(format!(
                "{name} is a constant of {} and cannot be assigned",
                data.class_name
            )));
        }
    }
    attr_set(obj, name, value)
}

/// A receiver that has no methods is a catchable `AttrError`.
pub fn object_class_id(recv: &Value) -> DogeResult<u32> {
    match recv {
        Value::Object(o) => Ok(o.borrow().class_id),
        _ => Err(no_methods_error(recv)),
    }
}

/// `recv` is an object at every real call site; the non-object branch is a
/// defensive fallback that mirrors [`object_class_id`].
pub fn no_such_method(recv: &Value, method: &str) -> DogeError {
    match recv {
        Value::Object(o) => {
            let data = o.borrow();
            DogeError::attr_error(format!(
                "{} has no method {method}",
                with_article(&data.class_name)
            ))
        }
        _ => no_methods_error(recv),
    }
}

pub fn no_methods_error(recv: &Value) -> DogeError {
    DogeError::attr_error(format!("{} has no methods", recv.describe()))
}

/// `max` is `None` when the method is variadic.
pub fn method_arity_error(
    class: &str,
    method: &str,
    min: usize,
    max: Option<usize>,
    got: usize,
) -> DogeError {
    DogeError::type_error(crate::functions::arity_phrase(
        &format!("{class}.{method}"),
        min,
        max,
        got,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn set_then_get_round_trips_a_field() {
        let obj = Value::object(0, "Shibe");
        attr_set(&obj, "name", Value::str("kabosu")).unwrap();
        assert!(matches!(attr_get(&obj, "name").unwrap(), Value::Str(s) if &*s == "kabosu"));
    }

    #[test]
    fn binds_a_method_when_the_class_defines_it() {
        let obj = Value::object(0, "Shibe");
        let bound = attr_get_or_bind(&obj, "speak", &|cid, name| cid == 0 && name == "speak")
            .expect("speak binds");
        match bound {
            Value::BoundMethod(m) => {
                assert_eq!(&*m.method, "speak");
                assert!(matches!(&m.receiver, Value::Object(_)));
            }
            other => panic!("expected a bound method, got {}", other.type_name()),
        }
    }

    #[test]
    fn a_field_wins_over_a_method_of_the_same_name() {
        let obj = Value::object(0, "Shibe");
        attr_set(&obj, "speak", Value::int(1)).unwrap();
        let got = attr_get_or_bind(&obj, "speak", &|_, _| true).unwrap();
        assert!(crate::values_equal(&got, &Value::int(1)));
    }

    #[test]
    fn neither_field_nor_method_is_a_catchable_attr_error() {
        let obj = Value::object(0, "Shibe");
        let err = attr_get_or_bind(&obj, "fly", &|_, _| false).unwrap_err();
        assert_eq!(err.kind, ErrorKind::AttrError);
        assert_eq!(err.message, "a Shibe has no field or method fly");
    }

    #[test]
    fn binds_a_collection_method() {
        let list = Value::list(vec![]);
        let bound = attr_get_or_bind(&list, "append", &|_, _| false).expect("append binds");
        assert!(matches!(bound, Value::BoundMethod(_)));
        let err = attr_get_or_bind(&list, "nope", &|_, _| false).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    #[test]
    fn missing_field_is_a_catchable_attr_error() {
        let obj = Value::object(0, "Shibe");
        let err = attr_get(&obj, "tail").unwrap_err();
        assert_eq!(err.kind, ErrorKind::AttrError);
        assert_eq!(err.message, "a Shibe has no field tail");
    }

    #[test]
    fn attr_on_a_non_object_is_a_type_error() {
        let err = attr_get(&Value::int(1), "name").unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        let err = attr_set(&Value::int(1), "name", Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    #[test]
    fn class_id_reads_the_object_and_rejects_others() {
        assert_eq!(object_class_id(&Value::object(3, "Shibe")).unwrap(), 3);
        let err = object_class_id(&Value::int(1)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::AttrError);
    }

    #[test]
    fn no_such_method_names_the_class() {
        let err = no_such_method(&Value::object(0, "Shibe"), "fly");
        assert_eq!(err.kind, ErrorKind::AttrError);
        assert_eq!(err.message, "a Shibe has no method fly");
    }

    #[test]
    fn reading_a_builtin_method_without_a_call_hints_the_parentheses() {
        let err = attr_get(&Value::str("a"), "upper").unwrap_err();
        assert_eq!(err.message, "cannot read the field upper of a Str");
        assert_eq!(
            err.hint(),
            Some("upper is a method: add the parentheses to call it, .upper()")
        );
        assert_eq!(attr_get(&Value::str("a"), "nope").unwrap_err().hint(), None);
    }

    #[test]
    fn no_methods_error_names_the_type_with_its_article() {
        let err = no_methods_error(&Value::int(1));
        assert_eq!(err.kind, ErrorKind::AttrError);
        assert_eq!(err.message, "an Int has no methods");
        assert_eq!(
            no_methods_error(&Value::str("x")).message,
            "a Str has no methods"
        );
    }

    #[test]
    fn method_arity_error_matches_the_user_wording() {
        assert_eq!(
            method_arity_error("Shibe", "init", 2, Some(2), 1).message,
            "Shibe.init takes 2 arguments, got 1"
        );
        assert_eq!(
            method_arity_error("Shibe", "speak", 1, Some(1), 0).message,
            "Shibe.speak takes 1 argument, got 0"
        );
        assert_eq!(
            method_arity_error("Shibe", "greet", 1, None, 3).message,
            "Shibe.greet takes at least 1 argument, got 3"
        );
    }
}
