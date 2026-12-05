//! The session's tables: each file's home and scope, the callables, the
//! classes; looked up by the ids analysis and the loader hand out, or by name.

use std::collections::HashMap;
use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::Value;

use crate::names::Globals;
use crate::{Callable, ClassData, FileScope, Interp, ModuleRef};

impl Interp {
    /// Makes room for file `fid` and names it; its scope starts empty.
    pub(crate) fn reserve_file(&mut self, fid: u32, path: &str, home: u32) {
        let at = fid as usize;
        while self.home_of.len() <= at {
            self.home_of.push(self.home_of.len() as u32);
            self.scopes.push(FileScope::default());
        }
        *by_id_mut(&mut self.home_of, at) = home;
        self.sources.set_path(fid, path);
    }

    pub(crate) fn next_fid(&self) -> u32 {
        self.home_of.len() as u32
    }

    /// The file whose scope holds file `fid`'s top-level names.
    pub(crate) fn home(&self, fid: u32) -> u32 {
        *by_id(&self.home_of, fid as usize)
    }

    /// The scope file `fid`'s top-level names live in.
    pub(crate) fn scope_of(&self, fid: u32) -> &FileScope {
        by_id(&self.scopes, self.home(fid) as usize)
    }

    pub(crate) fn scope_of_mut(&mut self, fid: u32) -> &mut FileScope {
        let home = self.home(fid) as usize;
        by_id_mut(&mut self.scopes, home)
    }

    pub(crate) fn callable(&self, fn_id: usize) -> &Rc<Callable> {
        by_id(&self.callables, fn_id)
    }

    /// Registers `callable` and returns its `fn_id`.
    pub(crate) fn add_callable(&mut self, callable: Callable) -> usize {
        let fn_id = self.callables.len();
        self.callables.push(Rc::new(callable));
        fn_id
    }

    pub(crate) fn class(&self, class_id: u32) -> &Rc<ClassData> {
        by_id(&self.classes, class_id as usize)
    }

    /// `class_id` and each of its ancestors, nearest first.
    pub(crate) fn ancestry(&self, class_id: u32) -> impl Iterator<Item = u32> + '_ {
        dc::walk_ancestry(class_id, |cid| self.class(cid).parent, self.classes.len())
    }

    pub(crate) fn globals(&self, fid: u32) -> &Globals {
        &self.scope_of(fid).globals
    }

    pub(crate) fn import_ref(&self, fid: u32, name: &str) -> Option<ModuleRef> {
        self.scope_of(fid).imports.get(name).copied()
    }

    /// The value of top-level `name` of file `fid`, when it is bound.
    pub(crate) fn global(&self, fid: u32, name: &str) -> Option<Value> {
        self.globals(fid).get(name)
    }

    /// The class file `fid` defines as `name`: a module member.
    pub(crate) fn class_id_in(&self, fid: u32, name: &str) -> Option<u32> {
        self.scope_of(fid).class_ids.get(name).copied()
    }

    /// The class a `much` parent names in file `fid`: `module.Class` a class of
    /// that imported module, a plain name [`Interp::class_named`].
    pub(crate) fn parent_class(&self, fid: u32, parent: &dc::Parent) -> Option<u32> {
        match &parent.module {
            Some(module) => match self.import_ref(fid, module)? {
                ModuleRef::User(target) => self.class_id_in(target, &parent.name),
                ModuleRef::Stdlib(_) => None,
            },
            None => self.class_named(fid, &parent.name),
        }
    }

    /// The class `name` means in file `fid`: one it defines, else a built-in
    /// class, whose id is its position in the table.
    pub(crate) fn class_named(&self, fid: u32, name: &str) -> Option<u32> {
        self.class_id_in(fid, name).or_else(|| {
            dc::BUILTIN_CLASSES
                .iter()
                .position(|builtin| *builtin == name)
                .map(|at| at as u32)
        })
    }

    /// `Error` and the built-in error kinds, at class ids 0 to 12 as in every
    /// compiled program: each kind inherits `Error`.
    pub(crate) fn add_builtin_classes(&mut self) {
        for (id, name) in dc::BUILTIN_CLASSES.into_iter().enumerate() {
            let ctor_fn_id = self.add_callable(Callable::Ctor(id as u32));
            self.classes.push(Rc::new(ClassData {
                name: name.to_string(),
                parent: (id > 0).then_some(0),
                methods: HashMap::new(),
                fid: 0,
                consts: Vec::new(),
                ctor_fn_id,
            }));
        }
    }
}

/// The entry of `table` at `id`. Each id names an entry of the table it was made
/// from: the loader numbers files, analysis numbers functions and classes.
pub(crate) fn by_id<T>(table: &[T], id: usize) -> &T {
    table.get(id).unwrap_or_else(|| unknown_id(id))
}

pub(crate) fn by_id_mut<T>(table: &mut [T], id: usize) -> &mut T {
    table.get_mut(id).unwrap_or_else(|| unknown_id(id))
}

#[cold]
#[expect(
    clippy::panic,
    reason = "an id is only made from the table it indexes, so one past its end is a compiler bug the panic hook reports"
)]
fn unknown_id(id: usize) -> ! {
    panic!("compiler bug: id {id} names no entry of its table")
}
