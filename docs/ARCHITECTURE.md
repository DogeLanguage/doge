# Doge Architecture

For: where each concern lives in the compiler, the runtime, and the tooling, and the rules that keep
it there. **Check §0 first** for any new code; then Grep for `## <n>.`.
Not here: language semantics ([SYNTAX.md](SYNTAX.md), [STDLIB.md](STDLIB.md)), CLI behaviour and the
build cache ([CLI.md](CLI.md)), projects ([PACKAGING.md](PACKAGING.md)), and history (git has it).

| § | Contents |
| --- | --- |
| 0 | Where does X go? |
| 1 | Pipeline |
| 2 | Engines: compiled, interpreted, language server |
| 3 | Crates and their dependencies |
| 4 | Runtime model |
| 5 | Codegen |
| 6 | Dependency resolution boundary |
| 7 | Modularity contract |
| 8 | Maintenance |

## 0. Where does X go?

Every row has one owner. Putting it anywhere else is a contract violation (§7); the guards in
`crates/doge-guards/tests/` fail with the fix.

| You are adding or changing… | Owner | Also update | Guard |
| --- | --- | --- | --- |
| A builtin | `crates/doge-runtime/src/builtins.rs` (the function) + its wrapper in `crates/doge-runtime/src/natives.rs` + `BUILTINS` in `crates/doge-compiler/src/builtins.rs` | STDLIB.md `## Builtins`, writing-doge `references/stdlib.md`, the VS Code grammar | `builtins`, `every_table_function_has_a_native`, `skill_stdlib_mirror`, `editor_keywords_match` |
| A stdlib module or member | `crates/doge-runtime/src/stdlib/<module>.rs` (a `{module}_{member}` function) + its line in the `natives!` list in `crates/doge-runtime/src/natives.rs` + a `member!` line (or a constant) in `MODULES` in `crates/doge-compiler/src/stdlib.rs` | STDLIB.md: its `## Modules` row and its own section, `references/stdlib.md`, the VS Code grammar for a new module | `stdlib_modules`, `every_table_function_has_a_native`, `skill_stdlib_mirror`, `editor_keywords_match` |
| A collection method | `crates/doge-runtime/src/methods/<type>.rs`: its dispatch arm and the type's method list, which `METHOD_TABLES` reads | STDLIB.md `### <Type> methods`, `references/stdlib.md` | `methods`, `skill_stdlib_mirror` |
| A keyword | `KEYWORDS` in `crates/doge-compiler/src/keywords.rs`, then lexer and parser | SYNTAX.md §1, GRAMMAR.md, the writing-doge skill, the VS Code grammar and tokenizer | `keywords`, `editor_keywords_match` |
| A user-facing diagnostic | `crates/doge-compiler/src/check/` (the lexer and parser for syntax), with a new code in `diagnostics/codes.rs`, plus a `crates/doge-compiler/tests/fixtures/<case>.doge` with its blessed `.expected` | its entry in `crates/doge-compiler/ERROR_INDEX.md`; ERRORS.md when it sets a new pattern | `codegen_user_diagnostics`, `error_index`, `every_diagnostic_code_has_a_fixture` |
| A `Value` variant | `crates/doge-runtime/src/value/mod.rs`; the exhaustive matches in `ops/` lead to every other site | SYNTAX.md §3 type table | `value_variants` |
| An error category | `ErrorKind` in `crates/doge-runtime/src/error.rs` | SYNTAX.md §7 `err.type`, the writing-doge skill | `error_kinds` |
| A CLI subcommand or option | its entry in `COMMANDS` in `crates/dogelang/src/commands.rs` (parser, help, and guards read it), its handler in `crates/dogelang/src/main.rs`, its own module beside it | CLI.md `## Commands` (the owner), the README usage table, the writing-doge CLI list | `cli_commands`, `cli_flags` |
| An LSP feature | the analysis in `crates/doge-compiler/src/navigate/` or `complete.rs` (or another front-end module); `crates/doge-lsp/src/features.rs` maps it to `lsp-types` | CLI.md "Editor integration" | `crate_dependency_matrix` |
| A size or resource limit | a named constant: `crates/doge-runtime/src/ops/size.rs` for numbers, beside the operation it bounds otherwise | SYNTAX.md or STDLIB.md where the user meets it | none; review |
| A tutorial step or how-to recipe | `docs/TUTORIAL.md` or `docs/HOWTO.md`: they teach and link, and leave each fact to the reference doc that owns it | that reference doc, when the recipe needs a fact it lacks | `doc_examples_parse_and_check` |
| A language feature's test | `examples/<feature>.doge` + `.out`, run on both engines | none | `examples_have_out_or_are_imported` |
| A file or folder in a crate | the crate's `src/` | that crate's AGENTS.md `## Layout`; a new crate also gets a root crate-map row and a `CLAUDE.md` holding `@AGENTS.md` | `crate_layout`, `crates_have_agents_and_map_rows`, `tool_adapters_read_agents_md` |
| A third-party dependency | the crate's `Cargo.toml`, with a `#` comment saying why | §3 [Dependencies](#dependencies) | `deps_have_reasons`, `deps_table` |

## 1. Pipeline

```
script.doge
   │  lexer        (indentation-aware; fuses "oh no"; INDENT/DEDENT tokens)
   ▼
tokens ─────────── formatter (doge fmt: whitespace only, comments kept) ──► script.doge
   │  parser       (hand-written recursive descent; contextual keywords)
   ▼
AST
   │  loader       (follow `so` imports; load user `.doge` modules; cycle detection)
   ▼
Program (entry + modules)
   │  resolver     (every name bound to its slot; every function's frame laid out)
   ▼
   │  checks       (scopes, constants, control flow, module rules, every call site)
   ▼
   │  codegen      (emit one Rust source wiring every file together, using doge-runtime)
   ▼
generated .rs  ──rustc/cargo──►  native binary  ──►  cached & executed
```

A `so <name>` import names a built-in module, a declared **dependency** of the importing file's
project, or the user file `<name>.doge` next to the importer, in the
[resolution order](PACKAGING.md#import-resolution-order). When the entry lives in a project
(a directory with a `doge.toml`), the CLI first resolves the manifest's dependency graph into a map of
package-root → alias → entry file and hands it to the loader; a script with no manifest has no
dependencies. The loader parses every reachable file into one `Program`; the whole downstream
pipeline works on that.

Codegen keeps every file's top-level names in one flat Rust namespace by mangling with a per-file id:
the entry (file 0) uses the plain `f_`/`v_` scheme, and a module (file N) carries its id right after
the prefix (`f1_square`, `g1_ANSWER`). A digit can't start a doge identifier, so these never collide
with the entry's names. Every program embeds a per-file source table, so an uncaught runtime error
reports the module and line it actually came from.

The resolver (`resolve/`) is the one place that decides what a name means. It writes into the tree
where every use and binding lives at run time (a `Res`: a frame slot or cell, a global slot, a
top-level function, a builtin, an object, or a module) and lays out each function's frame
(`FrameLayout`: parameters, captured cells, locals). A lambda and a comprehension each get a frame
of their own too; a comprehension's first iterable resolves in the frame around it. It also applies declare-before-use and records
which names each function reads. The checker reports from those findings, the lints count from
them, and codegen and the interpreter read the slots, so no pass resolves a name on its own.

The formatter (`fmt/`) works on the token stream, not the AST, so it keeps every comment; a check
that the result lexes to the same tokens turns any difference into a compiler-bug report.

## 2. Engines: compiled, interpreted, language server

### Interpreter (`doge-interp`)

The transpile-and-build pipeline is the way a `.doge` file becomes a binary. For `doge repl`,
`doge test`, and any evaluation that should skip the rustc build, a second engine, `doge-interp`,
walks the same checked AST and evaluates it directly:

```
tokens → AST → (Program) → doge-interp: tree-walk → doge-runtime
```

It reuses the whole front end (`parse_repl` for snippets, `load_snippet_modules` for the modules a
snippet imports, `check_snippet` for a REPL session's accumulated scope) and calls the exact `doge-runtime` functions codegen would emit: the same
operators, builtins, `builtin_method`, error model, and `Rc`/`RefCell` cells. It mirrors codegen's
static facts (program-wide function ids, and a flattened class table with `super` resolved up the
ancestry) and shares the code that decides them: every name carries the resolver's slot, so a call
is a vector of plain values and cells laid out as codegen lays out its locals, and method lookup
walks parents with `walk_ancestry` from `symbols`. Closures, objects, and inheritance behave
identically.
Because behaviour lives in `doge-runtime`, the two engines cannot diverge: every `examples/*.doge`
with a `.out` runs through both and must produce the same bytes. The interpreter recurses on the
native stack (one Doge call nests several Rust frames), so the CLI runs it on a large-stack thread;
the catchable recursion limit, not a stack overflow, stops runaway recursion.

### Language server (`doge-lsp`)

`doge lsp` serves editors over LSP (stdin/stdout). Like `doge-interp`, it consumes the front end
rather than copying it:

```
editor ⇄ doge-lsp ⇄ doge-compiler (load + checks; navigate, hover, outline, complete, format)
```

Diagnostics run the exact `load` + `check_program` path `doge check` uses, so an editor squiggle and
the CLI never disagree. Each open file is checked as the entry of its own program, its imports read
from the open buffers before disk, and every diagnostic is published on the file it is in; a change
to a file checks every open file whose program read it again. Go to definition, find references,
document highlights, rename, and hover read `doge_compiler::Navigation`, which scopes no name
itself: it maps the resolver's `Res` on every use and binding (following captured cells out to
the frame that owns them) to a symbol; a top-level function, object, or constant (and a parameter a keyword argument
can name) is searched for in every workspace file that mentions it. Hover text for builtins and the
stdlib comes from STDLIB.md through a generated table. Completion calls `doge_compiler::complete`,
which falls back to a token scan when a mid-edit buffer does not parse. `doge-lsp` holds no language
knowledge: it tracks open buffers and maps `doge-compiler` results to `lsp-types`, in UTF-8
positions when the editor offers them and UTF-16 otherwise. Every message is handled on a thread
with `FRONT_END_STACK_BYTES` of stack whose boundary also catches a panic, so a compiler bug fails
one request instead of the server.

## 3. Crates and their dependencies

Each crate's own `AGENTS.md` lists its files (`## Layout`); this section only says what each crate
owns and what it may use.

| Crate | Owns |
| --- | --- |
| `doge-compiler` | source to Rust: keywords, lexer, parser, AST and its analyses, the program-wide symbol index, checks, formatter, completion, the builtin and module tables, codegen, the import loader, `doge.toml` parsing and dependency resolution |
| `doge-runtime` | what a value means at run time: `Value`, operators, builtins, objects, collection methods, the stdlib, concurrency, errors, the panic hook |
| `doge-interp` | evaluating the checked AST directly, for the REPL and `doge test` |
| `doge-lsp` | the language server: protocol glue over `doge-compiler` |
| `dogelang` | the `doge` binary: subcommands, the build cache, git dependency fetching |
| `doge-guards` | guard tests that keep the repo's rules honest; never published |

All crates share one version through `[workspace.package]`. A generated per-script crate depends on
`doge-runtime` by path in a dev checkout and by the compiler's own published version once `doge` is
installed, so an installed binary compiles scripts without the source tree beside it; how scripts
are built, keyed, and cached is in [CLI.md](CLI.md#build-cache).

### Dependencies

Internal edges are fixed by `DEPENDENCY_MATRIX` (`crate_dependency_matrix` guard); a third-party
dependency needs a stated reason (root rule 10) next to it in `Cargo.toml`.

| Crate | Internal dependencies | Third-party dependencies | Why |
| --- | --- | --- | --- |
| `doge-compiler` | none | `num-bigint`, `unicode-width` | integer literals of any size are carried at full width; a caret lines up under emoji and CJK text |
| `doge-runtime` | none | `regex`, `regex-syntax`, `ureq`, `rustls`, `url`, `num-bigint`, `num-traits`, `bigdecimal`, `sha2`, `hmac`, `subtle`, `getrandom`, `argon2`, `unicode-width`, `jiff` | linear-time regex for `hunt` (and its parser, to describe a bad pattern), HTTP(S) for `howl` with pure-Rust TLS and URL parsing (the `http` feature, on only for a script importing `howl`), the Int and Decimal digits and their conversion traits, reading Decimal text and converting it to and from Float, the `crypto` primitives and password hashing, an uncaught error's caret under emoji and CJK text, IANA time zones for `nap` |
| `doge-interp` | `doge-compiler`, `doge-runtime` | none | |
| `doge-lsp` | `doge-compiler` | `lsp-server`, `lsp-types`, `serde_json` | the LSP JSON-RPC transport and its types, synchronous and small |
| `dogelang` | `doge-compiler`, `doge-interp`, `doge-lsp`, `doge-runtime` | `ctrlc`, `fd-lock`, `rustyline` | `ctrlc`: Ctrl-C stops a REPL snippet (a signal handler needs `unsafe`); `fd-lock`: the build and fetch locks, an OS lock dies with its holder (std's needs Rust 1.89); `rustyline`: the REPL line editor (editing, history, completion, paste) |
| `doge-guards` | none | none | its tests read `doge-compiler` and `doge-runtime` as dev-dependencies |

## 4. Runtime model (`doge-runtime`)

- A value is a `Value` ([value/mod.rs](../crates/doge-runtime/src/value/mod.rs)): the user-facing types of
  [SYNTAX.md](SYNTAX.md#3-literals-and-types) §3, from an arbitrary-precision `Int` and an exact
  `Decimal` to shared `List`/`Dict` cells (`Rc<RefCell<…>>`, the Dict a hash-indexed,
  insertion-ordered `OrderedMap`) and the opaque `Socket`, `Pup`, and `Bowl` handles.
- All fallible operations return `Result<Value, DogeError>`; generated code threads `?` through, and
  `pls`/`oh no` compiles to a `match` on the block's `Result`. No panics on a user-program error; no
  `unsafe` anywhere.
- `bark` is a runtime print with doge-friendly `Display` formatting of values.
- Stdlib modules are Rust functions in the runtime, one per member, named `{module}_{member}`
  (`nerd_sqrt`, `fetch_read`).
- Objects are `Rc<RefCell<ObjectData>>`: a class id, the class name, and a field map, plus, on an
  instance of an error class, the `ErrorState` its built-in attributes read. Class ids 0 to 12 are
  `Error` and the error kinds (`ErrorKind` order) in every program and on both engines, so the
  runtime makes a caught built-in error an object of its class without asking the program.
  `attr_get`/`attr_set` read and write fields, and the runtime's `Dispatch` routes each method call
  through the program's generated method table. Inheritance (`many Child much Parent:`) is flattened at codegen: the runtime
  `ObjectData` has no parent pointer, and an instance carries only its own class id.
- Collection methods (`xs.append(1)`, `d.keys()`, `b.hex()`) are not modules: `Dispatch` forwards any
  non-`Object` receiver to `builtin_method` in the runtime (`methods/`), the collection counterpart of
  the object methods. It passes a callback onto its own `call_value` (the interpreter passes its own),
  so a method taking a function, `xs.sort(key)`, calls it while the sorting itself stays in the
  runtime. A builtin that needs the program the same way (`sorted` and `min`/`max` call a `key`,
  `isa` reads the class tree) takes an `Engine`: the compiled program's is `DISPATCH.engine(env)`,
  whose `lineage` table gives each class id its parent and its class value's `fn_id`; the
  interpreter is its own.
- Concurrency (`pack` module) keeps the single-threaded `Rc`/`RefCell` model by copying at the thread
  boundary rather than sharing. A `Value` is `!Send`, so `pack.rs` defines `Packed`, an owned,
  `Rc`-free mirror that *is* `Send`, plus `pack_value`/`unpack_packed` to deep-copy across. A pup
  (thread) gets its own single-threaded world: `pack.zoom` snapshots the callee, arguments, and globals
  into `Packed`, spawns a thread, and the pup rebuilds fresh `Value`s and runs. `Value::Pup` and
  `Value::Bowl` are opaque handles like `Value::Socket`; a bowl (channel) carries `Packed` through
  a shared queue that counts its holders, so `sniff` knows when no writer is left; it is shared (not
  copied) across the boundary, a socket transfers. No locks on the
  value hot path, no `unsafe`, and every misuse is a catchable error. Codegen emits a `pup_entry`
  trampoline + `snapshot_env` for the compiled path; `doge-interp` rebuilds a fresh interpreter over
  the same `Arc<Program>` on the pup's thread, so both engines behave identically (the examples parity
  suite covers `pack_*.doge`).

## 5. Codegen

Top-level state lives in a generated `Env` struct (the recursion depth and one field per top-level
bound name), threaded by `&mut` through `run` and every function, so a function
can read and reassign top-level names. `main` hands the sources and a closure to the runtime's
`run_main`, which keeps the sources for runtime warnings to point into, installs the panic hook
(a panic is a doge bug, reported as one, never a raw Rust panic), reads the arguments, and runs
the closure on a big-stack thread like the interpreter's; the closure builds the `Env`, calls `run`,
and turns an uncaught error into a doge-flavored message. The program forbids `unsafe` code. Generated from
`such age = 7` / `bark "age is " + str(age)`:

```rust
#![allow(warnings)]
#![forbid(unsafe_code)]
use doge_runtime::*;

static SITES: [Frame; 3] = [
    site(0, 2, 22, 2, 25, ""),
    site(0, 2, 6, 2, 26, ""),
    site(0, 2, 1, 2, 26, ""),
];
static L0: &[&str] = &[
    "such age = 7",
    "bark \"age is \" + str(age)",
    "wow",
    "",
];
static FILES: &[(&str, &[&str])] = &[
    ("examples/hello.doge", L0),
];

static STRS: [&str; 1] = [
    "age is ",
];
thread_local! {
    static STR_POOL: Vec<Value> = STRS.iter().map(|text| Value::str(text)).collect();
}
fn str_const(at: usize) -> Value {
    STR_POOL.with(|pool| pool[at].clone())
}

struct Env {
    depth: usize,
    v_age: Option<Value>,
}

fn main() -> std::process::ExitCode {
    run_main(FILES, || {
        let mut env = Env {
            depth: 0,
            v_age: None,
        };
        let result = run(&mut env);
        finish_run(result, FILES)
    })
}

fn run(env: &mut Env) -> DogeResult<()> {
    env.v_age = Some(Value::int(7i64));
    let _ = bark(&add(&str_const(0), &to_str(global_ref(&env.v_age, "age").at(&SITES[0])?)).at(&SITES[1])?).at(&SITES[2])?;
    Ok(())
}
```

Rules that make the generated Rust compile by construction (the "Rust never leaks" rule,
[ERRORS.md](ERRORS.md)):

- Hoisted names become fields or locals. Every `such`/`so` name, `for` variable, and `oh no` error
  name is bound once, where the resolver put it: as an `Env` field for a global slot, or as a
  `let mut v_<name>: Value = Value::None;` inside the function whose frame owns it. A global is
  `None` until a binding sets it, and a read through `global_get`/`global_ref` fails with a
  catchable `NameError` while it is; a local is never read before it is set, which the checker
  proves (definite assignment). A local a closure captures is a `Cell`: a loop renews the cells its
  body declares on each pass (`fresh`), and a loop variable or error name binds a new cell, so each
  pass's closures keep their own. A global that a function defined in a top-level loop captures
  holds an `Option<Cell>` the same way. A closure that names itself rebuilds its own value from its
  captures on entry (`itself`) rather than capturing the cell that holds it.
- Every identifier carries a `v_` prefix, so a Doge name that is a Rust keyword (`match`, `loop`,
  `type`) can never collide. The prefix is invisible to the user.
- Every fallible call carries its static site: `.at(&SITES[n])` names the file, the range of the
  failing expression or statement, and the function it is in. The site is attached only when the
  call fails, so the path that succeeds pays one branch it already had; each call that an error
  leaves through adds its own site, which builds the stack an uncaught error reports. The interpreter
  locates the same operations at the same ranges. Each file's source lines (`report_lines`, comments
  removed) are embedded in `FILES` under its `shown_path`, so the report shows them without any
  Rust backtrace, and `error_value` reads `err.file` and `err.line` from the raise site. A parameter default fails at the call that needed it.
- Each function, object (constructor and methods), and closure is a unit in a module of its own
  (`mod u_<n>`, items `pub(crate)`, imported back into the crate root by `use u_<n>::*`), so rustc
  splits a large program into codegen units it optimizes on parallel threads. `run`, `main`, the
  tables, and dispatch stay at the root.
- Each function is a wrapper + body pair. `f_<name>` counts the call against the recursion limit
  (`enter_call`), calls `b_<name>`, then `exit_call`s on every exit path, so the depth is always
  restored, even when the body returns via `?`. User arguments are passed before the shared `&mut env`
  so their borrows stay disjoint.
- Loops are labeled (`'lN`) and try blocks are labeled (`'pN`). A `pls` body is a labeled block; a
  fallible call inside it breaks to `'pN` (so `oh no` catches it) instead of `?`-ing out of the
  function, and `bork`/`continue` target the innermost loop label, which lets a `bork` cross an
  enclosing `pls`. With an `anyway` block, a `return`, `bork`, or `continue` leaving the body or
  handler breaks to its label too, recorded in a `jumpN` local (`Jump`); the cleanup runs, then the
  pending error is raised again or the jump resumed. `bonk` raises via `bonk_error`, and `error_value`
  turns a caught error into the `Error` object `oh no` binds: the raised object itself, or a new
  instance of a built-in error's class.
- Operators take their operands by reference: a variable is borrowed in place (a
  top-level one only when no later operand of the same call needs `env`), and
  `x += y` or `x = x + y` calls `add_assign`, which appends to an unshared Str or List
  in place.
- A Str literal, and an Int literal too large for an `i64`, is built once per thread: its text sits
  in the `STRS` (or `INTS`) table, the values are built on first use, and each use shares one
  (`str_const(n)`, an `Rc` count increment) instead of allocating it again. Only immutable
  values are pooled; a List or Dict literal is built fresh at every evaluation.
- A generated statement holds few values across its failure exits, however long the source:
  rustc gives each exit its own drops of the values the statement holds, so `n` values across `n`
  exits compile in quadratic time. An operator or postfix chain of two or more links
  (`a + b + c`, `x.f().g()`, `grid[i][j]`) is a block with one `chain` local and a statement per
  link. A List, Dict, or argument vector whose later items can fail is pushed item by item; a
  direct call's arguments and an interpolation's holes are bound to `let`s in order. The
  `codegen/tests/shape.rs` tests hold this for 1000-long sources.
- All logic lives in `doge-runtime`. Codegen emits only wiring (`add`, `eq`, `index_get`,
  `iter_value`, `bark`, `range`, `enter_call`, and so on), each fallible call threaded with `?` or the
  labeled-break form. `and`/`or` become short-circuiting Rust block expressions that yield a Bool.
- Each object becomes a constructor plus a method pair per method. `n_<id>` builds a
  `Value::object(id, "Shibe")` and runs `init`; every method is an `mf_`/`mb_` wrapper+body pair with
  `self` as its first parameter (so it counts against the recursion limit like any call). Each method
  also gets an `ma_` arm that binds a runtime argument list and calls its `mf_`. The generated
  `static DISPATCH` lists, per class id, every method name with its arm, sorted by name, and
  `call_method(recv, name, args, env)` hands the lookup to the runtime's `Dispatch`. Field access is `attr_get`/`attr_set`. Class ids are
  program-wide, so a module's objects import and construct by member (`utils.Shibe(…)`) just like its
  functions.
- Arguments bind to a header one way. `Params::bind_plan` (`ast/params.rs`) plans a call to a known
  callee, and `NativeSignature::bind` (`builtins.rs`) one to a builtin or stdlib function: the
  checker reports their errors and codegen emits the arguments in their slot order. A call through
  a value carries its keyword arguments (`CallArgs`) and binds when it runs, in both engines, with
  the runtime's `Signature::bind` (`bind.rs`): a dispatch arm, `call_native`, a collection method,
  and the interpreter's calls. The guard `run_time_binding_agrees_with_compile_time_binding` holds
  the two to the same results and words.
- Inheritance is compile-time flattening. `many Child much Parent:` gives `Child` a table entry for
  every method up its ancestry: an inherited method's entry is the ancestor's arm, an override the
  child's own. A child with no `init` constructs through the nearest ancestor's, and
  `super.method(args)` resolves statically to the ancestor `mf_`, called with the method's `self`
  (which the resolver writes into the node, so a closure in the method captures it). The parent is a
  class of the same file or of an imported module; the checker rejects an unknown parent or a cycle
  before codegen.
- Class constants are globals of their file, named `Class.NAME` (no variable can take that name), set
  where the class is defined. `Class.NAME` reads one statically; an instance read of a name some
  class has a constant of goes through the generated `class_const` table (`attr_get_member`).
- The `show` and `equals` hooks live in the runtime: displaying and comparing take the `Engine`,
  which asks whether an object's class has the hook and calls it.
- A stdlib member call emits its runtime function. `nerd.sqrt(16)` becomes
  `nerd_sqrt(&Value::int(16i64))`; a constant like `nerd.pi` calls its runtime function `nerd_pi()`.
  Arity and unknown-member errors are caught at compile time from the module table that mirrors the
  runtime.

Nested functions are closures. The resolver's frame layout (shared with the interpreter) says which
locals a nested function reads or writes; those become shared `Rc<RefCell<Value>>` cells, and the nested function is emitted as
a `c_`/`cb_` pair that takes its captured cells as leading parameters. A lambda is the same closure
with a body that returns its expression. A comprehension runs where it is written, as a Rust block
whose own names shadow any of the same spelling around it; it is no call. A call with a `many`
spread binds its arguments when it runs, so it goes through its callee's value (`call_value`), a
method call, or the parent method's arm. Functions are first-class
values: every top-level function, closure, builtin, and module function has a numeric `fn_id`, and a
`Value::Function` carries that id plus its captured cells. A call through a value runs the
`fa_<fn_id>` arm `DISPATCH` lists for that id; direct calls by name stay static and keep their
compile-time arity check. A builtin or module function's arm is one runtime
`call_native(name, min, max, &args, natives::<runtime_fn>)` (an `Engine` builtin's wrapper also
gets `DISPATCH.engine(env)`), the same call the interpreter makes. A
class name used as a value is the same machinery: each class gets one extra function arm that runs
its constructor, and the name
materializes as a `Value::Class` over that `fn_id`, a distinct value kind (prints `<class Name>`,
type `Class`) that `callee_function` unwraps just like a function, so the whole indirect-call path is
reused unchanged.

A method read off a value (`such f = a.speak`) has no `fn_id` (dispatch is name-based), so it is a
`Value::BoundMethod` carrying the receiver and the method name. A bare `obj.name` value read emits
`attr_get_or_bind`, which returns a field if there is one and otherwise binds the method (the
`class_has_method` gate, reading `DISPATCH`, for object receivers; the runtime's `METHOD_TABLES` for
a List or Dict). Indirect calls go through `call_value`: `Dispatch` routes a bound method like a
direct method call and anything else to its function arm. Both engines share this, so a stored method behaves the same
compiled or interpreted.

The generated crate's release profile (`script_crate::cargo_manifest` in `dogelang`) is
`opt-level = 3`, `codegen-units = 16`, no LTO, overflow checks on, stripped. Measured on a 12-core
i7-1265U: building a 6,700-line, 114-file project (wall / CPU seconds; 4 cores via `taskset`) and
a small script, and running `bench/*.doge` (median CPU of 11 runs, as a ratio to the chosen
profile):

| Profile | Project build | Small build | Run time |
| --- | --- | --- | --- |
| one module (no units), `opt-level = 3` | 25.4 / 26.4 (25.6 on 4 cores) | 0.2 | |
| **units, 16 codegen units, `opt-level = 3`** | **9.3 / 53 (14.4 on 4 cores)** | **0.2** | **1** |
| units, 1 codegen unit | 24.3 / 24.4 | 0.3 | 0.97 to 1.08 |
| units, 4 codegen units | 13.4 / 37 (14.6 on 4 cores) | 0.2 | 0.96 to 1.05 |
| units, `opt-level = 2` | 9.4 / 55 | 0.2 | 0.98 to 1.05 |
| units, `opt-level = 1` | 8.5 / 48 | 0.2 | 1.00 to 1.35 |
| units, `lto = "thin"` | 15.9 / 135 | 2.6 | 0.80 to 0.99 |
| units, `lto = "fat"` | 42.6 / 59 | 3.7 | 0.65 to 1.06 |

Splitting is what makes a large build fast; 16 units is fastest on 12 cores and as fast as 4 on
4 cores, and costs no run time. A lower `opt-level` saves under a tenth of the build and loses up
to a third of the run time. LTO speeds the hot loops by up to a third but makes every first run
of a small script ten times slower to build, which a `doge bark` edit-run loop pays each time.

## 6. Dependency resolution boundary

Projects and dependencies ([PACKAGING.md](PACKAGING.md)) split across the crate boundary.
`doge-compiler` owns everything that is pure parsing and filesystem: parsing `doge.toml`
(`manifest`), and walking the dependency graph into a package-root → alias → entry-file map
(`project::resolve_project`), resolving `path` dependencies from disk. It never touches the network or
the cache: git sources are handed to a caller-supplied closure. `dogelang` supplies that closure: it
shells out to `git`, caches clones under `<cache>/deps`, and pins resolved commits in `doge.lock`
(a pinned commit is always what is checked out). The
language server uses the same resolution through `dogelang`'s `doge_lsp::Dependencies`: as the
user types it only reads clones already in the cache, and a missing one is fetched on a background
thread with progress, pinned in `doge.lock` as `doge build` would, while the request loop keeps
answering. This keeps `doge-compiler` free of network and cache I/O while the CLI and the LSP share
one resolver.

## 7. Modularity contract

Every change keeps these; the guards in `crates/doge-guards/tests/` enforce them and their messages
name the fix.

1. One home per concern (§0, root `AGENTS.md` crate map). A list (modules, builtins, methods,
   keywords, subcommands, dependencies) has one owner doc; everywhere else links to it.
2. `check` and `codegen` never depend on each other; shared facts live in `ast/` and `symbols`.
3. Every user-facing diagnostic comes from the front end (`check/`), so `doge check`, the LSP, and the
   REPL report what a build would.
4. Generated Rust is thin glue: behaviour, including any branch on a value, lives in a
   `doge-runtime` function codegen calls.
5. A panic is a compiler bug: outside tests, every panicking call says `compiler bug: …`, and anything
   a user program can reach returns a `DogeError` or a `Diagnostic` instead. In `doge-runtime`,
   clippy enforces it: no indexing, slicing, unchecked machine arithmetic, or print macros.
6. Crate edges follow `DEPENDENCY_MATRIX`; third-party dependencies carry a reason.
7. Files stay small enough to read: 500 production lines, 800 test lines; split by concern.

### Common violations (wrong → right)

| Wrong | Right | Guard |
| --- | --- | --- |
| A user-facing diagnostic raised in `codegen/` | Raise it in `check/` with a fixture; codegen may only `expect("compiler bug: …")` | `codegen_user_diagnostics` |
| Emitted `if`/`while`/`match`/`for` logic in generated Rust | A `doge-runtime` function, emitted as one call | `codegen_emitted_control_flow` |
| A list copied into a doc, AGENTS.md, or skill | A link to the owner doc (§0) | `lists_live_in_owner_docs` |
| `expect("…")`, `unreachable!()`, or `panic!` without a reason | `expect("compiler bug: …")`, or a catchable `DogeError` | `panics_are_compiler_bugs` |
| `items[i]`, `a + b` on machine ints, or `#[allow(clippy::…)]` in `doge-runtime` or `doge-interp` | `get`, iterators, checked/saturating math; a genuine invariant takes `#[expect(clippy::…, reason)]` | `no_panic_lints` |
| A second keyword list in a tool or editor | `doge_compiler::keyword_names()` | `keywords`, `editor_keywords_match` |
| A crate edge outside the matrix | Move the code to the crate that owns it | `crate_dependency_matrix` |
| A second copy of the colour rule (reading `NO_COLOR`, `CLICOLOR`, `TERM`) | `doge_runtime::use_color` | `one_colour_rule` |
| A file over the line limit | Split it by concern into a directory module | `file_sizes` |

## 8. Maintenance

- Run `cargo test -p doge-guards --locked` first; every failure names the owner file and the fix.
- Performance: `scripts/bench.sh` times `bench/*.doge` on both engines against `bench/baseline.tsv`.
- A new crate, folder, or file: update that crate's `## Layout` (and the root crate map for a crate),
  then run the **maintaining-agents** skill.
- At a size cap: trim before asking for more. Remove how-it-works text the code and tests already
  carry, facts another doc owns, and history.
- A deliberate runtime message change re-blesses the message snapshot in the same change:
  `DOGE_BLESS=1 cargo test -p doge-guards --test messages`.
- Allowlists and counters only shrink. Raising a cap, a limit, or a ratchet ceiling needs the owner's
  approval.
- Duplicated code fails the `dup` stage (`.jscpd/rust.json`, threshold 0): copies drift apart as one
  gets fixed and the other does not, so extract a shared helper instead of raising the limit.
- Add only the line that says where a new piece lives and why; behaviour belongs in code, tests, and
  the spec docs.
