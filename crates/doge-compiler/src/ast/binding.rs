//! What the resolver (`crate::resolve`) writes into the tree: where every name
//! lives at run time. The parser leaves each one [`Res::Unresolved`]; the
//! checker, codegen, and the interpreter only read what the resolver decided.

/// Where one use or binding of a name lives at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Res {
    /// Fresh from the parser, or a name nothing binds (the checker reports it).
    #[default]
    Unresolved,
    /// A plain slot of the running function's frame.
    Local(u32),
    /// A shared cell of the running function's frame: the cells it captured come
    /// first, then its own locals that a nested function captures.
    Cell(u32),
    /// A slot of the file's globals: a top-level variable or constant, or a
    /// function defined in a top-level block.
    Global(u32),
    /// A slot of the file's globals that holds a shared cell: a name a top-level
    /// loop or handler binds afresh on each pass, which a function defined there
    /// captures.
    GlobalCell(u32),
    /// A top-level function of the file: a slot of its globals.
    Function(u32),
    /// A builtin, by its position in [`crate::BUILTINS`].
    Builtin(u32),
    /// An object the file defines, found by its name.
    Class,
    /// A module the file imports, found by its name.
    Module,
}

impl Res {
    /// Whether the name is bound by a function frame (its own or captured).
    pub fn is_frame(self) -> bool {
        matches!(self, Res::Local(_) | Res::Cell(_))
    }

    /// Whether the name is a variable: a frame slot or a global slot.
    pub fn is_variable(self) -> bool {
        matches!(
            self,
            Res::Local(_) | Res::Cell(_) | Res::Global(_) | Res::GlobalCell(_)
        )
    }
}

/// How a function's frame holds its names, decided once for every engine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameLayout {
    /// Where the definition binds its own name: a cell of the enclosing frame for
    /// a nested function, a global for a top-level one. Unresolved for a method.
    pub binds: Res,
    /// Each bound value in order (`self` for a method, each parameter, then the
    /// variadic), as a [`Res::Local`] or [`Res::Cell`].
    pub params: Vec<Res>,
    /// Where the body reaches the function's own name, when it does: bound on
    /// entry to the running function, so a recursive closure never captures the
    /// cell that holds it. Unresolved otherwise.
    pub itself: Res,
    /// Each captured name, sorted, with where the enclosing frame holds it. A
    /// closure value carries these cells in this order: `Cell(i)` is the `i`th.
    pub captures: Vec<(String, Res)>,
    /// Every other name the body binds, in first-seen order, with its slot.
    pub locals: Vec<(String, Res)>,
    /// How many plain slots the frame has.
    pub values: u32,
    /// How many cells the frame has, its captures included.
    pub cells: u32,
}
