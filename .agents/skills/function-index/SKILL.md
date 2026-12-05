---
name: function-index
description: >
  Index every Rust definition in Doge's crates (fn, struct, enum, trait, type, const, static, impl,
  macro_rules!; tests skipped) as file:line, then query it to find the files a change touches and
  the existing code to reuse instead of reimplementing. Use before changing Rust under `crates/`:
  a new or extended runtime builtin, stdlib member, parser rule, check, or codegen arm, or a new
  helper that might already exist. Not for writing `.doge` programs or editing docs.
---

# Function Index Skill

Duplication starts with writing a function without knowing a similar one exists. Build the index
once, then reason about reuse before writing a line.

## Step 1: build the index (once per worktree, again after large changes)

```sh
mkdir -p target && find crates -path '*/src/*' -name '*.rs' ! -name tests.rs ! -path '*/tests/*' -print0 \
  | sort -z | xargs -0 awk '
FNR == 1 { skip = 0; pending = 0 }
skip { next }
/^#\[cfg\(test\)\]/ { pending = 1; next }
pending && /^mod [a-z_]+ *\{/ { skip = 1; next }
{ pending = 0 }
/^[[:space:]]*(pub(\([^)]*\))? )?((const|async) )*(fn|struct|enum|trait|type|const|static|impl|macro_rules!)[[:space:]<]/ {
  sub(/^[[:space:]]+/, ""); print FILENAME ":" FNR ": " $0 }' > target/function-index.txt
```

One line per definition (`path:line: signature`). It skips test files, `tests/` folders, and the
`#[cfg(test)] mod tests { … }` block that ends a file (clippy keeps it last). It lives in this
worktree's `target/`, so parallel worktrees never share a stale index. **Never print the whole
file**: query it with grep.

## Step 2: query the index against the task

Grep the index case-insensitively for 2 to 4 keywords from the task, including Doge keywords and
their internal names (`bark|print`, `pls|try|catch`, `bork|break`, `such|declare|let`,
`much|param`). Name hits and path hits are both signal. Iterate until you can name the 3 to 6 most
relevant files; read only those.

## Step 3: classify reuse before reading any file

- **Direct reuse:** an existing function already does it; import and call it.
- **Near-reuse:** it does most of it; add a parameter with a default so existing callers are
  unaffected, instead of writing a variant copy.
- **Duplication risk:** the new function would share a non-trivial body with an existing one;
  extract a shared helper instead of copying.
  1. Identify the parameters that differ between the two use cases.
  2. Put the helper in the lowest shared location: the same module if both callers live there,
     otherwise the lowest crate both can reach (`doge-runtime` for value behaviour,
     `doge-compiler` for compilation helpers).
  3. Make the **existing** function delegate to the helper (same signature, no callers broken) and
     check its tests still pass.
  4. Implement the new function on the helper.

Be specific: "`add` (`crates/doge-runtime/src/ops/arith.rs`) already handles X; the new function
only differs in Y, so parameterize Y instead of copying."

## Step 4: confirm the plan (only when refactoring existing code)

If Step 3 changes an **existing** function's signature or extracts it into a shared helper, state
the plan (what moves, which files and tests it touches) and confirm before touching anything. This
is the only gate; once confirmed, execute without further pauses.

## What this skill does not do

- Read full file bodies: that happens after Step 2 names the files.
- Refactor unrelated code found in the index: flag the duplication, keep the change scoped.
