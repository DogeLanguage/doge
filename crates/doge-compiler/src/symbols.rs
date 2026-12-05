//! Program-wide symbol facts, built once per [`Program`] and owned by neither the
//! checker nor codegen so both can read them without depending on each other.

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, FuncDefRef, Params, Stmt};
use crate::modules::{Program, ProgramFile};
use crate::stdlib::Module;

/// A file's top-level names, gathered once so any file's code can resolve calls,
/// constants, and members into another file. Indexed program-wide by `file_id`.
pub(crate) struct FileTable {
    pub(crate) funcs: HashMap<String, Params>,
    pub(crate) consts: HashSet<String>,
    /// The constants whose value can never be a function: a literal, a
    /// comprehension, or an operator's result. Calling one is a compile error.
    pub(crate) plain_consts: HashSet<String>,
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
        let mut classes = ClassTable::default();
        for file in &program.files {
            classes.add_script(file.file_id, &file.script.stmts);
        }
        ProgramIndex {
            files: program.files.iter().map(file_table).collect(),
            classes: classes.link(),
        }
    }

    pub(crate) fn file(&self, file_id: u32) -> &FileTable {
        &self.files[file_id as usize]
    }

    pub(crate) fn class(&self, id: u32) -> Option<&Class> {
        self.classes.get(id as usize)
    }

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

fn file_table(file: &ProgramFile) -> FileTable {
    file_table_of(
        &file.script.stmts,
        file.stdlib_imports.iter().cloned().collect(),
        file.user_imports.iter().cloned().collect(),
    )
}

/// The [`FileTable`] of the top-level statements `stmts`, with its imports
/// already resolved.
pub(crate) fn file_table_of(
    stmts: &[Stmt],
    stdlib_imports: HashMap<String, &'static Module>,
    user_imports: HashMap<String, u32>,
) -> FileTable {
    let mut funcs = HashMap::new();
    let mut consts = HashSet::new();
    let mut plain_consts = HashSet::new();
    let mut func_members = Vec::new();
    let mut class_members = Vec::new();
    let mut const_members = Vec::new();
    for stmt in stmts {
        match stmt {
            Stmt::FuncDef { name, params, .. } => {
                funcs.insert(name.clone(), params.clone());
                func_members.push(name.clone());
            }
            Stmt::ObjDef { name, .. } => {
                class_members.push(name.clone());
            }
            Stmt::ConstDecl { name, expr, .. } => {
                consts.insert(name.clone());
                if never_callable(expr) {
                    plain_consts.insert(name.clone());
                }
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
        plain_consts,
        members: func_members,
        stdlib_imports,
        user_imports,
    }
}

/// Whether `expr` evaluates to something no call can take: no operator, literal,
/// or comprehension yields a function.
fn never_callable(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::StrInterp { .. }
            | Expr::Bool { .. }
            | Expr::None { .. }
            | Expr::List { .. }
            | Expr::Dict { .. }
            | Expr::Set { .. }
            | Expr::Comprehension { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
    )
}

/// Classes gathered in id order, with each one's parent still a name: a parent may
/// be declared after its child, so parents resolve only in [`ClassTable::link`].
#[derive(Default)]
pub(crate) struct ClassTable {
    classes: Vec<Class>,
    parent_names: Vec<Option<String>>,
}

impl ClassTable {
    /// Add one class to file `file_id`; its id is its position in the table.
    pub(crate) fn add(
        &mut self,
        file_id: u32,
        name: String,
        parent: Option<String>,
        methods: Vec<(String, Params)>,
    ) {
        self.classes.push(Class {
            file_id,
            name,
            id: self.classes.len() as u32,
            parent: None,
            methods,
        });
        self.parent_names.push(parent);
    }

    /// Add every top-level `many Name:` in `stmts`, in source order.
    pub(crate) fn add_script(&mut self, file_id: u32, stmts: &[Stmt]) {
        for stmt in stmts {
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
                self.add(file_id, name.clone(), parent.clone(), methods);
            }
        }
    }

    /// Resolve every parent name to a class of the same file. An unresolved name
    /// only survives in an unchecked program, and simply leaves `parent` as `None`.
    pub(crate) fn link(self) -> Vec<Class> {
        let mut classes = self.classes;
        for (id, parent) in self.parent_names.iter().enumerate() {
            if let Some(parent) = parent {
                let file_id = classes[id].file_id;
                classes[id].parent = classes
                    .iter()
                    .find(|c| c.file_id == file_id && &c.name == parent)
                    .map(|c| c.id);
            }
        }
        classes
    }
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
