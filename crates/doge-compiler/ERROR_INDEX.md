# Doge error index

Every compile diagnostic has a stable code, shown after its headline (`(error E0301)`), and every
runtime error has a kind, the value of `err.type`. `doge explain <code or kind>` prints the entry
for it from this file, which is built into `doge`. How the messages read is in
[docs/ERRORS.md](../../docs/ERRORS.md); the codes are registered in
`crates/doge-compiler/src/diagnostics/codes.rs`.

Codes are grouped by what they are about: `E01xx` the characters of a script, `E02xx` its structure,
`E03xx` names, `E04xx` functions and calls, `E05xx` objects, `E06xx` imports and modules, `E07xx`
projects, `W08xx` deprecations, `E09xx` doge's own bugs. An `E` code is an error, which stops the
build; a `W` code is a warning, which is reported while the program still builds and runs. A code is
never reused.

## Compile diagnostics

### E0101: unknown character

Headline: `very error. much confuse.`

A character outside a string or comment that means nothing in Doge, such as `@` or `$`.

```doge
bark 1 @ 2
wow
```

Fix: remove the character, or put the text in a string: `bark "1 @ 2"`.

### E0102: tab indentation

Headline: `very tab. much confuse.`

A line is indented with a tab. Doge measures blocks in spaces, and a tab has no fixed width.

```doge
if true:
	bark 1
wow
```

Fix: indent with spaces (four per level is the convention `doge fmt` keeps).

### E0103: indentation mismatch

Headline: `very indent. much confuse.`

A line steps back out to an indentation that no enclosing block uses.

```doge
if true:
        bark 1
    bark 2
wow
```

Fix: line the statement up with the block it belongs to, or with an outer block.

### E0104: unclosed bracket

Headline: `very open. much bracket.`

A `(`, `[`, or `{` is never closed. A bracket lets a statement run over several lines, so the
error points at the opener when the script ends.

```doge
such xs = [1, 2
bark xs
wow
```

Fix: add the matching `)`, `]`, or `}`.

### E0105: unterminated string

Headline: `very string. much unfinished.`

A string has no closing `"` on its line, or a multiline string (`"""`) has no closing `"""` before
the script ends. Only a multiline string spans lines.

```doge
bark "hello
wow
```

Fix: close it on the same line, write `\n` for a line break inside it, or make it a multiline
string that opens and closes with `"""`.

### E0106: unknown escape

Headline: `very escape. much confuse.`

A backslash in a string is followed by a character that is no escape.

```doge
bark "a\qb"
wow
```

Fix: use a known escape (`\n \t \r \0 \" \\ \{ \} \xNN \u{…}`), or write `\\` for a backslash.

### E0107: bad hex escape

Headline: `very hex. much confuse.`

A `\x` escape is not two hex digits naming an ASCII character (`00` to `7f`).

```doge
bark "\xzz"
wow
```

Fix: write two hex digits, like `\x0d`; for higher code points use `\u{…}`.

### E0108: bad unicode escape

Headline: `very unicode. much confuse.`

A `\u{…}` escape does not hold 1 to 6 hex digits naming a real character.

```doge
bark "\u{110000}"
wow
```

Fix: name a valid code point, like `\u{1f436}`.

### E0109: empty interpolation hole

Headline: `very empty. much hole.`

A `{}` in a string holds no expression.

```doge
bark "empty {}"
wow
```

Fix: put an expression inside, or write `\{` for a literal brace.

### E0110: unclosed interpolation hole

Headline: `very hole. much open.`

A `{` in a string starts an interpolation that never closes on its line.

```doge
bark "oops {1 + 2"
wow
```

Fix: add the closing `}`, or write `\{` for a literal brace.

### E0111: Float literal too big

Headline: `very float. much big.`

A Float literal is past the largest Float (about 1.8e308).

```doge
bark 1.5e400
wow
```

Fix: for an exact value write a Decimal, `dec("1.5e400")`; a whole number without a fraction is an
Int, which has no such limit.

### E0112: malformed number

Headline: `very number. much confuse.`

A number literal runs into letters or misplaced underscores, or a `0x`/`0o`/`0b` literal has a digit
its base does not allow. Names cannot start with a digit.

```doge
such 9lives = 9
wow
```

Fix: start a name with a letter or `_` (`lives9`), put a space between a number and a name or
keyword (`1 if`), keep each `_` between two digits (`1_000`), and use only the digits of the base
(`0xff`, `0o755`, `0b1010`).

### E0113: exponent without digits

Headline: `very exponent. much empty.`

A number ends in `e`, `e+`, or `e-` with no exponent digits after it.

```doge
bark 1e
wow
```

Fix: write the exponent's digits, like `1e5` or `2.5e-3`.

### E0114: leading zero

Headline: `very zero. much lead.`

A whole number written with a leading `0`, such as `010`. Some languages read that as octal (8) and
others as decimal (10), so doge reads it as neither. A number of zeros alone (`0`, `00`) is fine,
and so is a Float (`0.5`, `0e5`).

```doge
bark 010
wow
```

Fix: write `0o10` for the octal number, or `10` for the decimal one.

### E0115: text after an opening `"""`

Headline: `very multiline. much crowded.`

A multiline string's opening `"""` ends its line; its text starts on the next one, and its closing
`"""` sits on a line of its own.

```doge
bark """much text"""
wow
```

Fix: start the text on the next line and close the string with `"""` on a line of its own, or use a
normal `"…"` string for one line.

### E0116: multiline line indented less than its close

Headline: `very multiline. much dedent.`

The indentation of a multiline string's closing `"""` is removed from every content line, so no
line with text may be indented less than it.

```doge
such text = """
    much indent
  such less
    """
wow
```

Fix: indent the line at least as far as the closing `"""`, or move the closing `"""` left.

### E0117: unknown format spec

Headline: `very format. much confuse.`

A format spec after a hole's `:` is not of the shape
`[[fill]align][sign][0][width][, or _][.precision][type]`: an unknown type letter, a part out of
order, a `.` with no digits, or `,` grouping with a type that writes no decimal digits.

```doge
bark "{3:q}"
wow
```

Fix: use a type from `f e % x X o b` and put the parts in order, like `{price:>10,.2f}`; group
hex, octal, or binary digits with `_`.

### E0118: hole inside a format spec

Headline: `very format. much dynamic.`

A format spec is fixed text checked when the script compiles, so it cannot hold a `{…}` hole.

```doge
such w = 8
bark "{3:>{w}}"
wow
```

Fix: pad with a method instead, like `str(x).pad_start(w)`.

### E0119: precision without decimals

Headline: `very format. much precision.`

A `.precision` counts digits after the point, so the spec must end with a type that writes them:
`f`, `e`, or `%`.

```doge
bark "{3.14159:.2}"
wow
```

Fix: add the type, like `{x:.2f}`.

### E0120: empty format spec

Headline: `very format. much empty.`

A `:` in a hole starts a format spec, and nothing follows it.

```doge
bark "{3:}"
wow
```

Fix: drop the `:`, or add a spec like `{x:.2f}`.

### E0121: format width too wide

Headline: `very format. much wide.`

A format spec's width or precision is past 65535.

```doge
bark "{3:>100000}"
wow
```

Fix: use a width or precision of at most 65535.

### E0201: unexpected token

Headline: `very error. much confuse.`

Doge read something other than what the grammar allows at that point; the message names both.

```doge
bark )
wow
```

Fix: write what the message says doge expected there. A common slip gets its own fix: two items
without a comma (`[1 2]`), a second value after `bark` or `return` (`bark 1, 2`: wrap them in a
List), `is` for `==`, `lambda` for `much`, and `*xs` for `many xs` in a call.

### E0202: missing wow

Headline: `very incomplete. such missing wow.`

A function, object, or the script itself ended without its closing `wow`.

```doge
such age = 7
bark age
```

Fix: close every `such name:` function, every `many Name:` object, and the script with `wow`.

### E0203: code after wow

Headline: `very extra. much after wow.`

Statements follow the `wow` that ends the script. Doge stops reading there.

```doge
bark 1
wow
bark 2
```

Fix: move the statements above the final `wow`, or remove them.

### E0204: a Python habit

Headline: `very python. much habit.`

`def` or `class` where Doge has its own keywords.

```doge
def greet():
    return 1
wow
```

Fix: define a function with `such greet much name:` and an object with `many Name:`.

### E0205: chained comparison

Headline: `very chain. much compare.`

Two comparisons are chained, as in `1 < x < 10`. Doge does not chain them.

```doge
such x = 5
bark 1 < x < 10
wow
```

Fix: join the two comparisons with `and`: `1 < x and x < 10`.

### E0206: ternary without else

Headline: `very half. much ternary.`

An `a if cond` expression has no `else` branch.

```doge
such x = 1 if true
wow
```

Fix: add the else value: `1 if true else 2`.

### E0207: missing block

Headline: `very flat. much empty.`

A line ending in `:` (or a `pls`) is not followed by an indented block.

```doge
if true:
bark 1
wow
```

Fix: indent the body under the line that opens it.

### E0208: not an assignment target

Headline: `very target. much confuse.`

The left side of `=` is not something that can be assigned, such as a slice or a call.

```doge
such xs = [1, 2, 3]
xs[0:2] = 9
wow
```

Fix: assign to a name, an item (`xs[0]`), or a field (`dog.name`).

### E0209: augmented assignment to several targets

Headline: `very many. much augment.`

An operator assignment such as `+=` has more than one target.

```doge
such a = 1
such b = 2
a, b += 1
wow
```

Fix: update each target on its own line.

### E0210: extra values

Headline: `very many. much value.`

A single-name declaration or assignment is given a comma-separated list of values.

```doge
such z = 1, 2
wow
```

Fix: give the left side one name per value (`such y, z = 1, 2`), or wrap the values in a list.

### E0211: destructuring without values

Headline: `very unpack. much incomplete.`

A target list such as `such a, b` has no `=` and values.

```doge
such a, b
wow
```

Fix: give it values: `such a, b = [1, 2]`.

### E0212: nested too deeply

Headline: `very deep. much nest.`

Brackets, blocks, and operator chains such as `- - x` nest more than 200 levels deep.

```doge
bark ((((((((((((((((((((1))))))))))))))))))))
wow
```

(The example shows the shape; the error starts past 200 levels.)

Fix: give an inner part its own name with `such`, or move it into a function.

### E0213: another language's syntax

Headline: `very foreign. much syntax.`

A spelling from another language where doge has its own: `print "x"` or `print(x)` (doge says
`bark`), `else if` (`elif`), `&&` / `||` / `!` (`and` / `or` / `not`), `===` / `!==` (`==` / `!=`),
`=` in an `if` or `while` condition (`==`), `x++` (`x += 1`), a `;` at a line end, a `{` opening a
block (a `:` and an indented body), `let` / `var` / `const` (`such` / `so`), `function` / `fn` /
`func` (`such`), `import` (`so`), `try` / `catch` / `except` (`pls` / `oh no`), `raise` / `throw`
(`bonk`), `break` (`bork`), and `elsif` (`elif`). A user's own function named `print` or `raise`
stays a plain call.

```doge
such x = 1
if x == 1 && x < 2:
    bark x
wow
```

Fix: write the doge spelling the message names; where it is a plain swap, the fix shows the line
rewritten, and `doge check --format json` carries it as an edit.

### E0214: mixed braces

Headline: `very braces. much mixed.`

A `{…}` literal that mixes Dict items (`key: value`) with Set items (a bare value). The first item
decides: a `:` after it makes a Dict, anything else a Set, and every later item must be the same
kind. An empty `{}` is a Dict; an empty Set is `set()`.

```doge
such tags = {"a": 1, "b"}
wow
```

Fix: give every item a key for a Dict, or drop every `:` for a Set.

### E0215: a statement in a much function

Headline: `very inline. much statement.`

A `much x: …` function value holds one expression, its result. A statement (`bark`, `return`,
`such`, `bonk`, an `if` block, an assignment, …) cannot be its body.

```doge
such action = much x: bark x
wow
```

Fix: give it a name and a body (`such action much x:`, the statements, then `wow`), or make the body
an expression. A `return` in front of the expression is dropped: `much x: x * 2` already returns
`x * 2`.

### E0216: much without a colon

Headline: `very much. much colon.`

A `much` function value lists its parameters, then a `:`, then its body. The `:` is missing.

```doge
such double = much x x * 2
wow
```

Fix: put a `:` after the parameters (`much x: x * 2`), or right after `much` when there are none
(`much: 42`). In a `{…}` hole the `:` starts a format spec, so a `much` function written bare
there is reported here too: put it in parentheses (`"{(much x: x + 1)(2)}"`).

### E0217: filter before the for

Headline: `very filter. much misplaced.`

A comprehension's `if` filter comes after its `for` clause. Written before it, the `if` reads as
the start of an `a if b else c` value with no `else`.

```doge
such xs = [3, -1, 4]
bark [x if x > 0 for x in xs]
wow
```

Fix: move the filter after the loop: `[x for x in xs if x > 0]`. To pick between two values per
item, write the whole `a if b else c`.

### E0218: many outside a call

Headline: `very spread. much lost.`

`many xs` spreads a List into a call's arguments, and only there. In a List, Set, or Dict literal,
or as a value of its own, it means nothing.

```doge
such xs = [1, 2]
bark [0, many xs]
wow
```

Fix: join Lists with `+` (`[0] + xs`), or spread into a call (`f(0, many xs)`).

### E0220: pls without a handler

Headline: `very pls. much alone.`

A `pls` block is followed by neither an `oh no` handler nor an `anyway` cleanup block, so it would
do nothing a plain block does not.

```doge
pls
    bark 1
bark 2
wow
```

Fix: add `oh no err!` (or a bare `oh no!`) or `anyway` below the block.

### E0221: anyway without pls

Headline: `very anyway. much lost.`

An `anyway` block starts a statement of its own. It only cleans up after the `pls` block (and its
`oh no` handler) right above it.

```doge
anyway
    bark 1
wow
```

Fix: put it right after the `pls` block, or after its `oh no` block.

### E0222: anyway with a colon

Headline: `very anyway. much colon.`

`anyway` opens its block bare, like `pls`: its header has no `:`.

```doge
pls
    bark 1
anyway:
    bark 2
wow
```

Fix: drop the `:`.

### E0223: alias without a name

Headline: `very alias. much missing.`

An import's `aka` is not followed by the name it binds.

```doge
so nerd aka
wow
```

Fix: name the alias: `so nerd aka n`.

### E0301: unknown name

Headline: `very unknown. much name.`

A name is read that is not declared at that point: not a variable, function, object, import, or
builtin.

```doge
bark nmae
wow
```

A `much` function inside a function that calls itself through the variable it is being assigned to
(`such walk = much n: … walk(n - 1)`) reads that variable before its line finishes; the hint says
to define it as a function, `such walk much n:` … `wow`, instead.

Fix: declare it first (`such nmae = …`), or fix the spelling. A standard library module used without
its import (`nerd.sqrt(4)`) gets the import to add: `so nerd`.

### E0302: name defined twice

Headline: `very twice. much name.`

A function, object, import, method, or parameter reuses a name already defined in the same scope;
`such` declares a name the scope may already hold (to change a variable, drop `such`); a `so`
constant takes the name of an earlier variable; or a loop variable or caught error's name reuses a
name its scope binds otherwise, or the variable of a loop around it. The diagnostic marks where the
name was first defined.

```doge
such greet:
    return 1
wow

such greet:
    return 2
wow
wow
```

Fix: rename one of them, or drop `such` to reassign: `x = 5`.

### E0303: assignment before declaration

Headline: `very undeclared. much assign.`

A plain assignment targets a name that was never declared. Declaring is `such`; `x = …` only
reassigns.

```doge
x = 1
wow
```

Fix: declare it with `such x = 1`.

### E0304: constant reassigned

Headline: `very const. much fixed.`

A name declared with `so NAME = …` is assigned again, or bound again in the same scope: by another
`so`, by `such`, as a loop variable, as a caught error's name, or by unpacking. A function may still
use the name for a parameter or a local of its own.

```doge
so LIMIT = 3
LIMIT = 4
wow
```

Fix: declare it with `such` if it changes, or use another name.

### E0305: function reassigned

Headline: `very function. much fixed.`

A function's name is the target of an assignment.

```doge
such greet:
    return 1
wow
greet = 2
wow
```

Fix: pick a different variable name.

### E0306: object reassigned

Headline: `very object. much fixed.`

An object definition's name is the target of an assignment.

```doge
many Shibe:
    such speak:
        return 1
    wow
wow
Shibe = 2
wow
```

Fix: pick a different variable name.

### E0307: module reassigned

Headline: `very module. much fixed.`

A module, or one of its members, is the target of an assignment. Modules are read-only.

```doge
so nerd
nerd.pi = 3
wow
```

Fix: keep the value in a variable of your own: `such pi = 3`.

### E0308: return outside a function

Headline: `very return. much lost.`

`return` appears at the top level or in an object body, outside any function.

```doge
return 1
wow
```

Fix: move it into a `such name:` function, or drop it.

### E0309: bork outside a loop

Headline: `very bork. much nowhere.`

`bork` (break) appears where no `for` or `while` loop encloses it in the same function.

```doge
bork
wow
```

Fix: use `bork` inside a loop; to leave a function early, use `return`.

### E0310: continue outside a loop

Headline: `very continue. much nowhere.`

`continue` appears where no loop encloses it in the same function.

```doge
continue
wow
```

Fix: use `continue` inside a `for` or `while` loop.

### E0311: name might not be set

Headline: `very unset. much maybe.`

A function's variable, or a top-level one, is read where some path to the read has not set it:
it is set only inside an `if`, a loop that may run zero times, or a `pls` that may fail before
setting it, or the read comes before the line that sets it. A nested function counts as reading
every variable it captures wherever it is used (a variable declared only below the nested function
is already an unknown name inside it, E0301, and is not reported again here), and a function defined in a top-level loop keeps
that pass's variables, so they must be set where it is defined. A `much` function value captures
where it is made, so what it reads from its scope must be set there, and a comprehension reads as
it runs, including its own variables, which a `for` clause sets only for the clauses after it. A
global read inside a function is checked when it runs instead (a `NameError`). A class constant's
initializer reads like a top-level `so` on its `many` line, and reading a constant of the same class
that is defined below it is reported too.

```doge
such pick much c:
    if c:
        such v = 1
    return v
wow
bark pick(true)
wow
```

Fix: declare the variable before the block (`such v = none`) and assign it inside (`v = 1`), or
move the read below the line that sets it.

### E0312: jump out of anyway

Headline: `very anyway. much escape.`

A `return`, `bork`, or `continue` inside an `anyway` block would leave it, throwing away what the
`pls` left pending: an error still propagating, or a value being returned. A loop that sits
entirely inside the `anyway` block may use `bork` and `continue` freely.

```doge
such first much xs:
    for x in xs:
        pls
            bark x
        anyway
            return x
    return none
wow
bark first([1])
wow
```

Fix: move the `return`, `bork`, or `continue` after the `pls` block.

### W0301: unreachable code

Headline: `very unreachable. much skip.`

A warning: a statement after a `return`, `bork`, `continue`, or `bonk` in the same block, or after
an `if`/`elif`/`else` or `pls`/`oh no` whose every branch leaves the block, can never run. A
function or object defined there still counts, since doge defines those before running the block.

```doge
such f:
    return 1
    bark "never"
wow
bark f()
wow
```

Fix: remove the code, or move it above the line that leaves the block.

### W0302: unused variable

Headline: `very unused. much lonely.`

A warning: a variable a function binds (with `such`, `so`, or as a `for` loop variable) that it
never reads, or a comprehension's variable that nothing in the comprehension reads. Reading it
anywhere in the function, including in a nested function, counts as a use.
Parameters, `oh no` error names, top-level names, and names starting with `_` are never reported.

```doge
such f:
    such unused = 1
    return 2
wow
bark f()
wow
```

Fix: use the variable, remove it, or name it with a leading `_` (`_unused`, `for _ in …`) to show
it is unused on purpose.

### W0303: shadowed builtin

Headline: `very shadow. much builtin.`

A warning: a variable, constant, parameter, function, object, loop variable, caught error's name,
or import takes the name of a builtin, which then means the binding in the whole scope (the whole
file for a top-level name, the whole function for a local). A loop variable, a caught error's
name, and a comprehension variable hide the builtin only inside their loop, handler, or
comprehension.

```doge
such len = 3
bark len
wow
```

Fix: rename the binding if the builtin is still needed there.

### E0401: wrong number of arguments

Headline: `very args. much wrong.`

A call passes more or fewer arguments than the function, method, constructor, or builtin accepts.
The message states what it accepts and the hint shows its parameters. A call with a `many xs`
spread is counted when it runs (a catchable `TypeError` with the same wording), so here it is
reported only when the arguments written without a spread are already too many ("got at least").
A keyword call that passes enough arguments but leaves a required parameter unfilled names it:
`greet is missing parameter name`.

```doge
bark len(1, 2, 3)
wow
```

Fix: pass the arguments the hint lists.

### E0402: required parameter after a default

Headline: `very order. much default.`

A parameter without a default follows one with a default.

```doge
such f much a = 1, b:
    return a
wow
wow
```

Fix: move the defaulted parameters to the end: `such f much b, a = 1:`.

### E0403: many is not last

Headline: `very rest. much greedy.`

A `many rest` parameter or collector target is followed by another one.

```doge
such xs = [1, 2, 3]
such a, many rest, c = xs
wow
```

Fix: put `many rest` last.

### E0404: default is not a literal

Headline: `very default. much dynamic.`

A parameter default is an expression rather than a literal.

```doge
such f much a = 1 + 2:
    return a
wow
wow
```

Fix: use a literal (`0`, `"hi"`, `true`, `none`, `[ ]`, `{ }`), and compute anything else in the
body.

### E0405: positional after keyword argument

Headline: `very order. much muddle.`

A positional argument follows a keyword argument.

```doge
such f much a, b:
    return a
wow
bark f(a = 1, 2)
wow
```

Fix: put positional arguments first: `f(2, a = 1)` names each one once.

### E0406: repeated keyword argument

Headline: `very keyword. much repeat.`

A keyword argument is given twice, or names a parameter already filled by position.

```doge
such greet much name:
    return name
wow
bark greet("kabosu", name = "cheems")
wow
```

Fix: pass each argument once.

### E0407: unknown keyword argument

Headline: `very keyword. much unknown.`

A keyword argument names no parameter of the callee, names its `many` parameter, which cannot be
filled by keyword, or names a required parameter of a builtin or stdlib function, which only a
position fills (`sorted(items = xs)`; optional parameters, like `reverse`, take keywords). Raised
where doge knows the callee at compile time; through a value the same mistake is a catchable
`TypeError` when the call runs.

```doge
such greet much name:
    return name
wow
bark greet(nmae = "kabosu")
wow
```

Fix: use a parameter name from the hint, or pass the value by position.

### E0408: keyword argument to an unknown callee (retired)

Headline: `very keyword. much dynamic.`

Retired: doge does not raise this code, and never gives it another meaning. Every call takes keyword
arguments. A call that reaches its callee through a value (a method, a function held in a variable,
a call with a `many xs` spread) binds them when it runs, where a keyword that names no parameter is
a catchable `TypeError`; [E0407](#e0407-unknown-keyword-argument) is its compile-time form.

### E0409: isa without a class

Headline: `very isa. much class.`

The second argument of `isa(x, cls)` is plainly not a class: a literal such as `"Int"`, or the
name of a function. `isa` tests class membership only; built-in types have names, not classes.

```doge
bark isa(3, "Int")
wow
```

Fix: compare the type name instead, `type(x) == "Int"`, or pass a class.

### E0501: unknown parent

Headline: `very parent. much unknown.`

An object inherits from a name that is not an object defined in the same file (or a built-in
class), or from `module.Class` where the file imports no user module of that name, or that module
defines no such class. A built-in class name that the file binds to a variable, function, or import
at the top level is not a class there either.

```doge
many Pup much Dog:
    such speak:
        return 1
    wow
wow
wow
```

Fix: define the parent in this file, fix its name, or import the module that defines it.

### E0502: inheritance cycle

Headline: `very loop. much family.`

Objects inherit from each other in a loop, so one would be its own ancestor.

```doge
many A much B:
    such go:
        return 1
    wow
wow
many B much A:
    such go:
        return 2
    wow
wow
wow
```

Fix: remove one of the `much` parents to break the loop.

### E0503: super outside a method

Headline: `very super. much lost.`

`super.method(…)` is used outside a method: in a plain function or at the top level. A function,
`much` function value, or comprehension written inside a method may call `super`, unless it binds a
`self` of its own (as a parameter), which hides the method's.

```doge
such go:
    return super.go()
wow
wow
```

Fix: call `super` only inside a method of an object with a parent.

### E0504: super without a parent

Headline: `very super. much orphan.`

`super` is used in a method of an object that declares no parent.

```doge
many A:
    such go:
        return super.go()
    wow
wow
wow
```

Fix: give the object a parent (`many A much Base:`), or call the method directly.

### E0505: unknown super method

Headline: `very super. much unknown.`

`super.method(…)` names a method no ancestor defines.

```doge
many A:
    such go:
        return 1
    wow
wow
many B much A:
    such go:
        return super.run()
    wow
wow
wow
```

Fix: check the method name against the parent's methods.

### E0506: super as a value

Headline: `very super. much confuse.`

`super` is written without a `.method(…)` call. It exists only to call a parent method.

```doge
many A:
    such go:
        return super
    wow
wow
wow
```

Fix: call a parent method: `super.go()`.

### E0507: statement in an object body

Headline: `very object. much confuse.`

An object body holds something other than methods and `so NAME = …` constants.

```doge
many A:
    bark 1
wow
wow
```

Fix: move it into a method (such as `init`), or out of the object.

### E0508: nested object

Headline: `very nested. much object.`

A `many` definition appears inside a function or block. Objects live at the top level.

```doge
such make:
    many A:
        such go:
            return 1
        wow
    wow
    return 1
wow
wow
```

Fix: move the object definition to the top level.

### E0509: bonk of a class

Headline: `very bonk. much class.`

`bonk` names a class instead of an error value: `DogMissing` is the class, `DogMissing(…)` builds
one to raise.

```doge
many Timeout much Error:
    such describe:
        return "slow"
    wow
wow
bonk Timeout
wow
```

Fix: build an instance: `bonk Timeout()`.

### E0510: Error attribute assigned

Headline: `very error. much readonly.`

A method of an `Error` class assigns `self.type`, `self.message`, `self.file`, `self.line`, or
`self.hint`, or the class declares a constant (`so hint = …`) or a method of one of those names.
Doge keeps those on every `Error`: the message comes from `super.init(message)`, the rest from
where the error is raised, so `err.hint` would never reach a constant or method of that name.

```doge
many Timeout much Error:
    such init:
        self.type = "slow"
    wow
wow
bark Timeout().type
wow
```

Fix: pick another name, such as `self.kind` or `so KIND = …`; set the message with
`super.init(message)`.

### E0511: show with parameters

Headline: `very show. much args.`

A method named `show` takes parameters. `show` is the display hook: `bark`, `str()`,
interpolation, and display inside a collection call it with none.

```doge
many Point:
    such show much style:
        return "Point"
    wow
wow
wow
```

Fix: drop the parameters, or rename the method.

### E0512: equals with the wrong parameters

Headline: `very equals. much args.`

A method named `equals` does not take exactly one parameter. `equals` is the equality hook: `==`,
`!=`, and List `in`, `count`, `index_of`, and `remove` call it with the other value.

```doge
many Point:
    such equals:
        return true
    wow
wow
wow
```

Fix: take the other value: `such equals much other:`, or rename the method.

### E0513: class constant assigned

Headline: `very constant. much class.`

A class constant (`so NAME = …` in a class body) is assigned through `self.NAME = …` or
`Class.NAME = …`. A constant is bound once, when its class is defined. Assigning it through any
other object is a catchable `AttrError` at run time.

```doge
many Point:
    so ORIGIN = "origin"

    such move:
        self.ORIGIN = "elsewhere"
    wow
wow
wow
```

Fix: use a field with another name.

### E0514: unknown class constant

Headline: `very constant. much unknown.`

`Class.NAME` names no constant of the class or its ancestors. A class name offers only its
constants; methods are called on an instance.

```doge
many Point:
    so ORIGIN = "origin"
wow
bark Point.ORIGN
wow
```

Fix: check the name, or define it in the class: `so NAME = …`.

### W0501: bonk of a plain object

Headline: `very bonk. much plain.`

`bonk` raises an instance of a class that does not inherit `Error`. It still raises, but as a plain
`Bonk` whose message is the object's display form (`<Shibe>`), so the handler cannot read its
fields or catch it by class.

```doge
many Shibe:
    such init much name:
        self.name = name
    wow
wow
bonk Shibe("kabosu")
wow
```

Fix: make the class an error, `many Shibe much Error:`; the fix edits the root of the family when
this file defines it.

### E0601: unknown module

Headline: `very import. much unknown.`

`so name` names neither a built-in module, a declared dependency, nor a `name.doge` beside the
importing file; or a path import points at no file.

```doge
so nope
wow
```

Fix: create `nope.doge` next to the script, fix the name, or import a built-in module.

### E0602: import of the main script

Headline: `very import. much self.`

An import points back at the script being run. It runs statements, so it is no module.

```doge
so "main.doge"
wow
```

Fix: move the shared definitions into their own file and import that from both.

### E0603: unreadable module

Headline: `very import. much unreadable.`

The module file exists but could not be read, for example for lack of permission.

Fix: check the file the hint names and its permissions.

### E0604: file shadows a built-in module

Headline: `very shadow. much confuse.`

A path import's file has the name of a built-in module (`lib/nerd.doge`), so it would bind that
module's name. A bare `so nerd` always means the built-in module.

```doge
so "lib/nerd.doge"
wow
```

Fix: name the module with `aka`: `so "lib/nerd.doge" aka my_nerd`, or rename the file.

### E0605: ambiguous import

Headline: `very ambiguous. much confuse.`

A name is both a dependency declared in `doge.toml` and a `name.doge` file beside the importer.

Fix: rename the file or the dependency alias.

### E0606: import cycle

Headline: `very loop. much import.`

Modules import each other in a loop; the message spells out the chain.

Fix: move what both need into a third module, or drop one of the imports.

### E0607: statement in a module

Headline: `very loose. much module.`

An imported file holds a statement that would run on import. A module only defines functions,
objects, constants, and imports.

Fix: wrap the statement in a function, or move it to the main script.

### E0608: nested import

Headline: `very nested. much import.`

`so name` appears inside a function or block. Imports live at the top of the script.

```doge
such go:
    so nerd
    return 1
wow
wow
```

Fix: move the import to the top level.

### E0609: bad import path

Headline: `very path. much confuse.`

A string import path is absolute, uses `\`, does not end in `.doge`, or its file name is no plain
name to bind.

```doge
so "/abs/utils.doge"
wow
```

Fix: write a relative path with `/` separators to a `.doge` file with a plain name:
`so "lib/utils.doge"`.

### E0610: interpolated import path

Headline: `very import. much confuse.`

An import path contains a `{…}` hole. Imports are resolved before the script runs.

```doge
such x = "utils"
so "{x}.doge"
wow
```

Fix: write the path out: `so "utils.doge"`.

### E0611: unknown module member

Headline: `very module. much unknown.`

A module has no member of that name; the hint lists the members it has.

```doge
so nerd
bark nerd.cube(2)
wow
```

Fix: use a member the hint lists.

### E0612: module misused

Headline: `very module. much confuse.`

A module is used as a value or called, or a module constant is called like a function: a stdlib
constant, or a user module's constant whose value is a literal, a comprehension, or an operator's
result. A user module's constant that may hold a function (`so TRIPLE = much x: x * 3`) is called
through its value, like a variable.

```doge
so nerd
bark nerd.pi()
wow
```

Fix: use a member of the module (`nerd.sqrt(2)`), and read a constant without calling it
(`nerd.pi`).

### E0613: alias takes a module's name

Headline: `very alias. much shadow.`

An `aka` alias is the name of a built-in module, which binds only that module.

```doge
so hunt aka nerd
wow
```

Fix: pick another name: `so "nerd.doge" aka my_nerd`.

### E0614: module imported twice

Headline: `very import. much twice.`

A file imports one module twice under different names (a stdlib module, or one file reached by
two routes). One name per module keeps every call site unambiguous.

```doge
so nerd
so nerd aka n
wow
```

Fix: keep one import and use its name everywhere.

### W0601: unused import

Headline: `very import. much unused.`

A warning: a `so name` import whose name the file never uses. Importing a module never runs
anything, so an unused one only adds to what the file appears to need.

```doge
so nerd
bark 1
wow
```

Fix: remove the `so` line, or use the module.

### W0602: deprecated module member

Headline: `very old. much deprecated.`

A warning: a call to a module member that still works but will be removed in the next release.
The hint shows the same call in the form that replaces it, and an editor can apply that rewrite.
Every member of `strings` is deprecated: text helpers are methods on a Str (`s.upper()`,
`s.split(",")`), joining is `parts.join(sep)`, and `strings.contains(s, sub)` is `sub in s`.
`strings.index(s, sub)` becomes `s.index_of(sub)`, which gives `none` instead of `-1` when `sub`
is absent, so check any comparison with `-1` by hand. `nerd.min(a, b)` and `nerd.max(a, b)` become
the builtins `min([a, b])` and `max([a, b])`, which order a NaN as sorting does (after every other
number) instead of returning it whenever it appears.

```doge
so strings
bark strings.beeg("wow")
wow
```

Fix: write the call in its new form, here `"wow".upper()`, then delete `so strings`.

### E0701: invalid doge.toml

Headline: `very manifest. much confuse.`

A project's `doge.toml` is missing, unreadable, or not in the shape doge reads, or the `entry` it
names does not exist; the message names the line and the problem.

Fix: follow the manifest format in docs/PACKAGING.md.

### E0702: unresolved dependency

Headline: `very dependency. much missing.`

A dependency in `doge.toml` cannot be found: its path does not exist, it has no manifest, or a git
dependency is not fetched.

Fix: check the dependency's path or git source; `doge bark` fetches git dependencies.

### E0703: doge too old

Headline: `very doge. much old.`

The project's `doge` requirement in `doge.toml` asks for a newer doge than the one running.

Fix: update doge with `cargo install dogelang --locked`.

### E0704: doge too new

Headline: `very doge. much new.`

The project's `doge` requirement in `doge.toml` excludes the running doge, which is newer than the
requirement allows.

Fix: install a doge that matches the requirement, or widen the project's `doge` requirement.

### E0705: stale lockfile

Headline: `very lock. much stale.`

`doge.lock` cannot serve a git dependency as declared: under `--locked` it has no commit for the
dependency, or it pins a commit the repository does not have.

Fix: run `doge update` (or build without `--locked`), then commit `doge.lock`.

### E0706: git not found

Headline: `very git. much missing.`

A git dependency has to be fetched, and no `git` program is on the `PATH`.

Fix: install git from https://git-scm.com.

### E0707: git fetch failed

Headline: `very git. much fail.`

git could not clone, fetch, or check out a dependency, or the repository has no such tag, branch,
or commit; the message carries git's reason.

Fix: check the dependency's `git` url and its `rev`, `tag`, or `branch`.

### E0708: dependency cache not writable

Headline: `very disk. much sad.`

doge could not write a git dependency into its cache directory.

Fix: free some disk space, or set `DOGE_CACHE_DIR` to a writable directory.

### E0709: no dependency cache

Headline: `very cache. much trouble.`

doge could not find or create its cache directory, so it has nowhere to fetch git dependencies to.

Fix: set `DOGE_CACHE_DIR` to a writable directory.

### W0801: deprecated Dict.remove

Headline: `very old. much deprecated.`

A warning: a call to `Dict.remove` that still works but will be removed in a future release. It is
printed on stderr while the program runs, pointing at the call, the first time a Dict's `remove` is called in that run: a
List and a Set have their own `remove`, so only the running program can tell which one a call
reaches, and `doge check` cannot warn ahead of time.

Fix: write the call in its new form, `d.pop(key)`, which removes the key and returns its value
the same way; `d.pop(key, default)` gives `default` back when the key is absent.

### E0901: formatter bug

Headline: `very bug. much sorry.`

`doge fmt` would have changed what the script means, so it refused. This is a doge bug, not a
problem with the script.

Fix: report it at https://github.com/DogeLanguage/doge/issues with the script.

## Runtime error kinds

A runtime error stops the program unless a `pls` block catches it, where `oh no err!` binds it and
`err.type` names its kind. Each kind is a built-in class that inherits `Error`, so `isa(err,
KeyError)` tests for one and `many Missing much KeyError:` extends one. Uncaught, it prints the `very error. much broken.` report: its kind, the
failing expression's `path:line:column` under a caret with the message, and the calls that led
there ([ERRORS.md](../../docs/ERRORS.md)); the program exits with status 1.

### Error

The root class of every error. An `Error` raised as is, or an instance of a class that inherits it
directly (`many DogMissing much Error:`), whose `err.type` is its own class name.

```doge
bonk Error("much fail")
wow
```

Fix: catch it where it can be handled, with `pls`/`oh no`; test for a family with `isa(err, Error)`.

### TypeError

An operation got a value of a type it does not take, such as adding a Str and an Int, calling a
non-function, or indexing an Int.

```doge
bark "age: " + 5
wow
```

Fix: convert first: `"age: " + str(5)`.

### DivisionByZero

`/`, `//`, or `%` with a zero divisor.

```doge
bark 1 // 0
wow
```

Fix: check the divisor before dividing.

### Overflow

A number grew past what Doge can hold: an Int or Decimal past the per-number size limit, a Float
infinity or past-range value turned into an Int, or a repetition too large to build.

```doge
bark int(1e308 * 10)
wow
```

Fix: keep values in range, and check a Float is finite before turning it into an Int.

### IndexOutOfBounds

An index is past the end of a List or Str.

```doge
such xs = [1, 2]
bark xs[5]
wow
```

Fix: check `len(xs)` first, or loop with `for x in xs`.

### KeyError

A Dict has no entry for the key read.

```doge
such ages = {"kabosu": 18}
bark ages["cheems"]
wow
```

Fix: check with `key in ages` (or `ages.has(key)`) first.

### ValueError

A value of the right type that the operation cannot use, such as `int("dog")`.

```doge
bark int("dog")
wow
```

Fix: validate the input first, or catch the error with `pls`/`oh no`.

### IOError

A file, network, or process operation failed; the message says what the system reported.

Fix: check the path, permissions, or connection the message names.

### AttrError

A missing field or method, or a method called on a type that has none.

```doge
such xs = [1]
xs.shout()
wow
```

Fix: check the name against the type's methods in docs/STDLIB.md, or set the field first.

### Bonk

A value that is not an `Error` raised with `bonk`. The message is the value's display form.

```doge
bonk "much fail"
wow
```

Fix: catch it where it can be handled, with `pls`/`oh no`.

### AssertError

An `amaze` assertion found its condition false. The message is the one given after the comma, or
`such amaze. much false.`.

```doge
amaze 1 > 2, "math is broken"
wow
```

Fix: make the condition hold, or fix the assertion.

### RecursionLimit

Calls nested past the recursion limit (1000 deep), usually a recursion with no base case.

```doge
such down much n:
    return down(n + 1)
wow
bark down(0)
wow
```

Fix: give the recursion a base case, or turn it into a loop.

### NameError

A function, method, or module reads a global before the top-level line that sets it has run.

```doge
such peek:
    return later
wow
bark peek()
such later = 3
wow
```

Fix: set the global before calling the code that reads it.
