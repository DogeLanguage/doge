//! Program-wide symbol facts: each file's top-level names and imports, and every
//! class with its resolved parent and methods. Built once per [`Program`] and owned
//! by neither the checker nor codegen, so both can read it without depending on
//! each other.

use std::collections::{HashMap, HashSet};

use crate::ast::{FuncDefRef, Params, Stmt};
use crate::modules::{Program, ProgramFile};
use crate::stdlib::Module;

/// A file's top-level names, gathered once so any file's code can resolve calls,
/// constants, and members into another file. Indexed program-wide by `file_id`.
pub(crate) struct FileTable {
    /// Top-level function name → its declared parameters (with defaults/variadic).
    pub(crate) funcs: HashMap<String, Params>,
    pub(crate) consts: HashSet<String>,
    /// Public member names (functions, then classes, then constants) in source
    /// order, for hints.
    pub(crate) members: Vec<String>,
    /// This file's imports: local name → stdlib table entry.
    pub(crate) stdlib_imports: HashMap<String, &'static Module>,
    /// This file's imports: local name → target file id.
    pub(crate) user_imports: HashMap<String, u32>,
}

/// A top-level `many Name:` object definition. `id` is its program-wide index,
/// the class tag stored on every instance, assigned across every file so a
/// module's objects and the entry's never collide.
pub(crate) struct Class {
    /// The file this class is defined in: two files may each define a `Shibe`.
    pub(crate) file_id: u32,
    pub(crate) name: String,
    pub(crate) id: u32,
    pub(crate) parent: Option<u32>,
    /// Each method as `(name, params)`; `params` excludes the implicit `self`.
    pub(crate) methods: Vec<(String, Params)>,
}

/// Every file's [`FileTable`] (indexed by `file_id`) and every class (indexed by
/// class id, in file-then-source order).
pub(crate) struct ProgramIndex {
    pub(crate) files: Vec<FileTable>,
    pub(crate) classes: Vec<Class>,
}

/// The header of a class with no `init` anywhere in its ancestry: it constructs
/// from zero arguments.
static EMPTY_PARAMS: Params = Params {
    params: Vec::new(),
    vararg: None,
};

impl ProgramIndex {
    pub(crate) fn build(program: &Program) -> ProgramIndex {
        ProgramIndex {
            files: program.files.iter().map(file_table).collect(),
            classes: collect_classes(program),
        }
    }

    pub(crate) fn file(&self, file_id: u32) -> &FileTable {
        &self.files[file_id as usize]
    }

    pub(crate) fn class(&self, id: u32) -> Option<&Class> {
        self.classes.get(id as usize)
    }

    /// The class named `name` defined in file `file_id`, if any.
    pub(crate) fn class_in(&self, file_id: u32, name: &str) -> Option<&Class> {
        self.classes
            .iter()
            .find(|c| c.file_id == file_id && c.name == name)
    }

    /// `class`, then its parent, grandparent, and so on.
    pub(crate) fn ancestry<'a>(&'a self, class: &'a Class) -> impl Iterator<Item = &'a Class> {
        walk_ancestry(
            class,
            |c: &'a Class| c.parent.and_then(|id| self.class(id)),
            self.classes.len(),
        )
    }

    /// The nearest definition of `method` in `class`'s ancestry: its defining
    /// class and that method's parameters.
    pub(crate) fn resolve_method<'a>(
        &'a self,
        class: &'a Class,
        method: &str,
    ) -> Option<(&'a Class, &'a Params)> {
        self.ancestry(class).find_map(|c| {
            c.methods
                .iter()
                .find(|(name, _)| name == method)
                .map(|(_, params)| (c, params))
        })
    }

    /// The nearest `init` in `class`'s ancestry: its defining class and that
    /// `init`'s parameters.
    pub(crate) fn effective_init<'a>(
        &'a self,
        class: &'a Class,
    ) -> Option<(&'a Class, &'a Params)> {
        self.resolve_method(class, "init")
    }

    /// The parameters `class` constructs from: its effective `init`'s, or none.
    pub(crate) fn init_params<'a>(&'a self, class: &'a Class) -> &'a Params {
        self.effective_init(class)
            .map(|(_, params)| params)
            .unwrap_or(&EMPTY_PARAMS)
    }

    /// Every method callable on an instance of `class`, with the class that
    /// defines it (nearest override wins) and its parameters.
    pub(crate) fn effective_methods<'a>(
        &'a self,
        class: &'a Class,
    ) -> Vec<(&'a str, &'a Class, &'a Params)> {
        let mut out: Vec<(&str, &Class, &Params)> = Vec::new();
        for c in self.ancestry(class) {
            for (name, params) in &c.methods {
                if !out.iter().any(|(seen, _, _)| *seen == name.as_str()) {
                    out.push((name.as_str(), c, params));
                }
            }
        }
        out
    }
}

/// `start`, then each ancestor `parent_of` yields, nearest first, stopping after
/// `limit` entries. Callers pass their class count as `limit`: every acyclic chain
/// fits, and a cycle (which the checker rejects) can never loop forever.
pub fn walk_ancestry<K: Copy>(
    start: K,
    mut parent_of: impl FnMut(K) -> Option<K>,
    limit: usize,
) -> impl Iterator<Item = K> {
    std::iter::successors(Some(start), move |k| parent_of(*k)).take(limit)
}

/// Gather one file's top-level names and resolved imports into a [`FileTable`].
fn file_table(file: &ProgramFile) -> FileTable {
    let mut funcs = HashMap::new();
    let mut consts = HashSet::new();
    let mut func_members = Vec::new();
    let mut class_members = Vec::new();
    let mut const_members = Vec::new();
    for stmt in &file.script.stmts {
        match stmt {
            Stmt::FuncDef { name, params, .. } => {
                funcs.insert(name.clone(), params.clone());
                func_members.push(name.clone());
            }
            Stmt::ObjDef { name, .. } => {
                class_members.push(name.clone());
            }
            Stmt::ConstDecl { name, .. } => {
                consts.insert(name.clone());
                const_members.push(name.clone());
            }
            _ => {}
        }
    }
    func_members.extend(class_members);
    func_members.extend(const_members);
    FileTable {
        funcs,
        consts,
        members: func_members,
        stdlib_imports: file.stdlib_imports.iter().cloned().collect(),
        user_imports: file.user_imports.iter().cloned().collect(),
    }
}

/// Every object in the program, each with a program-wide class id (its position in
/// this list). The entry (file 0) is walked first, so its ids are unchanged from
/// the single-file case.
fn collect_classes(program: &Program) -> Vec<Class> {
    let mut classes: Vec<Class> = Vec::new();
    // Parallel to `classes`: parents resolve only once every class has an id,
    // since a parent may be declared after its child.
    let mut parent_names: Vec<Option<&String>> = Vec::new();
    for file in &program.files {
        for stmt in &file.script.stmts {
            if let Stmt::ObjDef {
                name,
                parent,
                methods,
                ..
            } = stmt
            {
                let methods = methods
                    .iter()
                    .filter_map(FuncDefRef::of)
                    .map(|def| (def.name.to_string(), def.params.clone()))
                    .collect();
                classes.push(Class {
                    file_id: file.file_id,
                    name: name.clone(),
                    id: classes.len() as u32,
                    parent: None,
                    methods,
                });
                parent_names.push(parent.as_ref());
            }
        }
    }
    // A parent is a class of the same file. An unresolved name only survives in an
    // unchecked program, and simply leaves `parent` as `None`.
    for id in 0..classes.len() {
        if let Some(parent) = parent_names[id] {
            let file_id = classes[id].file_id;
            classes[id].parent = classes
                .iter()
                .find(|c| c.file_id == file_id && &c.name == parent)
                .map(|c| c.id);
        }
    }
    classes
}

#[cfg(test)]
mod tests {
    use super::walk_ancestry;

    #[test]
    fn walk_ancestry_yields_start_then_parents() {
        let parents = [None, Some(0), Some(1)];
        let chain: Vec<usize> = walk_ancestry(2, |k| parents[k], parents.len()).collect();
        assert_eq!(chain, vec![2, 1, 0]);
    }

    #[test]
    fn walk_ancestry_stops_at_the_limit_on_a_cycle() {
        let parents = [Some(1), Some(0)];
        let chain: Vec<usize> = walk_ancestry(0, |k| parents[k], 3).collect();
        assert_eq!(chain, vec![0, 1, 0]);
    }
}
