//! Objects: method calls, `super`, constructors, and `Error.init`, the one
//! built-in method.

use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::{builtin_method, object_class_id, DogeResult, ErrorKind, Value};

use crate::call::call_args;
use crate::{Ctx, Interp, Template};

/// How a dynamic call of `Error.init` is named in its errors, as compiled.
const ERROR_INIT_LABEL: &str = "Error.init";

/// What a method name runs.
pub(crate) enum Method {
    User(Rc<Template>),
    /// `Error.init`, the one built-in method.
    ErrorInit,
}

impl Interp {
    pub(crate) fn call_method(
        &mut self,
        recv: Value,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
    ) -> DogeResult<Value> {
        if !matches!(recv, Value::Object(_)) {
            return builtin_method(&recv, name, call_args(args, kwargs), self);
        }
        let class_id = object_class_id(&recv)?;
        match self.method_of(class_id, name) {
            Some(method) => self.call_method_of(method, recv, args, kwargs, None),
            None => Err(doge_runtime::no_such_method(&recv, name)),
        }
    }

    /// Runs `method` on `recv`; `label` names a constructor's call.
    fn call_method_of(
        &mut self,
        method: Method,
        recv: Value,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: Option<&str>,
    ) -> DogeResult<Value> {
        match method {
            Method::User(template) => {
                let label = label.unwrap_or(&template.label).to_string();
                self.call_user(&template, (&[], None), args, kwargs, Some(recv), &label)
            }
            Method::ErrorInit => {
                let label = label.unwrap_or(ERROR_INIT_LABEL);
                let bound = self.bind_args(&dc::error_init_params(), args, kwargs, label)?;
                let message = bound.into_iter().next().unwrap_or(Value::None);
                doge_runtime::error_init(&recv, &message, self)
            }
        }
    }

    #[inline(never)]
    /// `receiver` is where the method's `self` is reached here.
    pub(crate) fn eval_super_call(
        &mut self,
        (method, receiver): (&str, dc::Res),
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let (target, self_value) = self.super_target(method, receiver, cx).expect(
            "compiler bug: the checker allows super only in a method whose parent class defines it",
        );
        let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
        let called = self.call_method_of(target, self_value, args, kwargs, None);
        self.at(called, cx, span)
    }

    /// The method and the receiver.
    fn super_target(&self, method: &str, receiver: dc::Res, cx: Ctx) -> Option<(Method, Value)> {
        let func = cx.func?;
        let target = self.method_of(func.super_class?, method)?;
        let self_value = self.slot_value(cx, receiver)?;
        Some((target, self_value))
    }

    /// What `name` runs on an instance of class `class_id`: the nearest
    /// definition up its ancestry, else `Error.init` for an error class.
    pub(crate) fn method_of(&self, class_id: u32, name: &str) -> Option<Method> {
        match self.resolve_method(class_id, name) {
            Some((template, _)) => Some(Method::User(template)),
            None if name == "init" && self.error_kind(class_id).is_some() => {
                Some(Method::ErrorInit)
            }
            None => None,
        }
    }

    /// The built-in error class nearest up `class_id`'s ancestry.
    fn error_kind(&self, class_id: u32) -> Option<ErrorKind> {
        let parent_of = |cid: u32| self.classes[cid as usize].parent;
        dc::walk_ancestry(class_id, parent_of, self.classes.len()).find_map(ErrorKind::of_class)
    }

    /// The nearest definition up the ancestry, with the class that defines it.
    pub(crate) fn resolve_method(&self, class_id: u32, name: &str) -> Option<(Rc<Template>, u32)> {
        let parent_of = |cid: u32| self.classes[cid as usize].parent;
        dc::walk_ancestry(class_id, parent_of, self.classes.len())
            .find_map(|cid| Some((self.classes[cid as usize].methods.get(name)?.clone(), cid)))
    }

    #[inline(never)]
    pub(crate) fn construct(
        &mut self,
        class_id: u32,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Value> {
        let class = self.classes[class_id as usize].clone();
        let object = match self.error_kind(class_id) {
            Some(kind) => doge_runtime::error_object(class_id, &class.name, kind),
            None => Value::object(class_id, &class.name),
        };
        match self.method_of(class_id, "init") {
            Some(init) => {
                self.call_method_of(init, object.clone(), args, kwargs, Some(label))?;
            }
            None => {
                // No `init` anywhere in the chain: construction takes no arguments.
                self.bind_args(&dc::Params::default(), args, kwargs, label)?;
            }
        }
        Ok(object)
    }
}
