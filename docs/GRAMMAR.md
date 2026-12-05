# Doge Grammar

A sketch of the grammar in EBNF. The parser is hand-written recursive descent
(contextual keywords demand it); this sketch is the reference it follows. For the
prose description of each construct see [SYNTAX.md](SYNTAX.md).

```ebnf
script      = { statement } , "wow" ;
statement   = decl | const | assign | if | for | while
            | func_def | obj_def | pls | return | bonk | amaze | bork | continue
            | import | expr_stmt | bark ;

decl        = "such" , names , "=" , rhs ;
const       = "so" , IDENT , "=" , expr ;
import      = "so" , ( IDENT | STRING ) , [ "aka" , IDENT ] ;
assign      = [ "very" ] , ( target , augop , expr           (* augmented: one target *)
                           | targets , "=" , rhs ) ;         (* plain / destructuring *)
augop       = ( "+" | "-" | "*" | "/" | "//" | "%" | "**"
              | "&" | "|" | "^" | "<<" | ">>" ) , "=" ;   (* e.g. += //= <<= *)
names       = IDENT , { "," , IDENT } , [ "," , "many" , IDENT ] ;
targets     = target , { "," , target } , [ "," , "many" , target ] ;
rhs         = expr , { "," , expr } ;    (* >=2 exprs build an implicit list, only
                                            opposite >=2 targets — see SYNTAX §4.1 *)
bark        = "bark" , expr ;
bonk        = "bonk" , expr ;
amaze       = "amaze" , expr , [ "," , expr ] ;   (* assert; optional failure message *)
func_def    = "such" , IDENT , [ "much" , params ] , ":" , block , "wow" ;
obj_def     = "many" , IDENT , [ "much" , IDENT , [ "." , IDENT ] ] , ":" ,
              ( NEWLINE | obj_body ) , "wow" ;
obj_body    = NEWLINE , INDENT , { func_def | const } , DEDENT ;
                                                        (* block of func_defs; "much IDENT" names a parent class *)
super_call  = "super" , "." , IDENT , "(" , [ call_args ] , ")" ;   (* positional args only *)
pls         = "pls" , block , ( catch , [ cleanup ] | cleanup ) ;
catch       = "oh no" , [ IDENT ] , "!" , block ;   (* a bare "oh no!" binds nothing *)
cleanup     = "anyway" , block ;                     (* opens bare, like pls *)
block       = NEWLINE , INDENT , { statement } , DEDENT ;

params      = param , { "," , param } , [ "," , "many" , IDENT ]
            | "many" , IDENT ;
param       = IDENT , [ "=" , literal ] ;     (* required params precede defaulted *)
call        = postfix , "(" , [ call_args ] , ")" ;
call_args   = arg , { "," , arg } ;
arg         = expr | "many" , expr | IDENT , "=" , expr ;
                                         (* keyword args follow positional ones and spreads *)
```

A `literal` here is a number, string, bool, `none`, a unary minus on a number, or a
list/dict/set of literals — see [SYNTAX.md](SYNTAX.md) §6.

## Expression precedence

Loosest to tightest, the recursive-descent parser layers expressions as:

```
ternary   = or , [ "if" , or , "else" , ternary ] ;   (* right-associative *)
or        → and → not → comparison
comparison= bitor , [ compare_op , bitor ] ;           (* non-chaining *)
bitor     → bitxor → bitand → shift → add → mul
unary     = ( "-" | "~" ) , unary | power ;
power     = postfix , [ "**" , unary ] ;               (* right-associative *)
postfix   = primary , { call | subscript | attr } ;
primary   = literal | IDENT | super_call | "(" , expr , ")" | lambda
          | list | dict | set | list_comp | dict_comp | set_comp ;
lambda    = "much" , [ params ] , ":" , expr ;         (* the body is greedy *)
list      = "[" , [ expr , { "," , expr } , [ "," ] ] , "]" ;
dict      = "{" , [ expr , ":" , expr , { "," , expr , ":" , expr } , [ "," ] ] , "}" ;
set       = "{" , expr , { "," , expr } , [ "," ] , "}" ;
list_comp = "[" , expr , comp_for , { comp_for | comp_if } , "]" ;
dict_comp = "{" , expr , ":" , expr , comp_for , { comp_for | comp_if } , "}" ;
set_comp  = "{" , expr , comp_for , { comp_for | comp_if } , "}" ;
comp_for  = "for" , names , "in" , or ;
comp_if   = "if" , or ;
subscript = "[" , ( expr | [ expr ] , ":" , [ expr ] , [ ":" , [ expr ] ] ) , "]" ;
```

`**` binds tighter than a unary minus on its left but its exponent is a full
unary expression (so `2 ** -1` parses). The bitwise levels are `|` < `^` < `&` <
shifts, all between the comparisons and `+`/`-`, matching Python.
At the `mul` level, `*` performs numeric multiplication or repeats a Str/List
when the other operand is an Int; both operand orders use the same grammar.

## Disambiguation

- `{` then `}` is an empty Dict; otherwise the token after the first item decides,
  `:` a Dict and anything else a Set, and a later item of the other form is a
  compile error (E0214)
- `such IDENT =` is a variable declaration
- `such IDENT :` or `such IDENT much …` is a function definition
- `many IDENT :` is an object definition; `many IDENT much IDENT :` inherits, the
  second name being the parent class, and `much MODULE . IDENT` names a class of an
  imported module (see [SYNTAX.md](SYNTAX.md) §8). Its body holds methods and
  `so NAME =` constants; a `wow` right after the header's line ends an empty body
- `so IDENT =` is a constant; `so IDENT` followed by a newline or `aka` is an
  import; `so STRING` is a string-path import; `aka IDENT` names what the import
  binds
- an import `so IDENT` resolves in order: a built-in module if one matches, then a
  declared dependency of the importing file's project, then the user module
  `IDENT.doge` next to the importing file (a name that is both a dependency and a
  sibling file is an ambiguity error); `so "sub/dir/NAME.doge"` names a user module
  by a `/`-separated path relative to the importing file and binds its stem `NAME`
  (see [SYNTAX.md](SYNTAX.md) §9 and [PACKAGING.md](PACKAGING.md))
- `much` introduces a function's parameters after `such NAME`, or a parent class
  after an object's `many NAME`; where an expression starts, it begins a lambda,
  whose parameters end at the `:`
- inside `[ … ]` or `{ … }`, a `for` right after the first item (or the first
  `key: value`) makes a comprehension; its iterables and filters are `or`-level, so
  the next `if` is a filter and a `for` ends the item (a filter before the first
  `for` is E0217)
- `super` only appears as `super.method(…)` inside a method body — never as a bare
  value or a field access
- `many` at statement level begins an object definition; inside a `much` parameter
  list it marks the trailing variadic parameter (`much host, many guests`); inside
  a destructuring target list it marks the trailing collector (`such a, many rest =
  xs`, `for k, many rest in …:`) — in both target uses it must be the last target
- a `such`/`for` header with a comma-separated target list is always a
  destructuring binding (a function or object header has a single name), so `=`
  and values must follow
- inside a call's parentheses, `IDENT =` begins a keyword argument and `many`
  a spread; every keyword argument must follow all positional ones and spreads.
  `many` where an expression starts outside a call's arguments is E0218
- inside `[ … ]`, a `:` switches a subscript from a plain index to a slice; each
  of the slice's three parts is optional (`xs[:2]`, `xs[::-1]`)
- brackets, blocks, and chains like `- - x` nest at most 200 levels (`E0212`)

## Lexer notes

- Indentation-aware: emits `INDENT`/`DEDENT` tokens (spaces only; a tab in leading
  whitespace is a compile error).
- Operators lex longest-match first, so `**=` beats `**` beats `*`, and `<<`/`>>`
  beat `<`/`>`. Every arithmetic and bitwise operator has an `op=` augmented form.
- `oh no` is a compound keyword: the lexer fuses adjacent `oh` + `no` tokens.
- A number is one of:

  ```
  int      = digits(DEC) | "0" , ( "x" | "X" ) , [ "_" ] , digits(HEX)
           | "0" , ( "o" | "O" ) , [ "_" ] , digits(OCT)
           | "0" , ( "b" | "B" ) , [ "_" ] , digits(BIN) ;
  float    = digits(DEC) , ( "." , digits(DEC) , [ exponent ] | exponent ) ;
  exponent = ( "e" | "E" ) , [ "+" | "-" ] , digits(DEC) ;
  digits(D) = D , { [ "_" ] , D } ;
  ```

  A `.` with no digit after it is not a fraction (`1.foo` is `1`, `.`, `foo`). Name
  characters glued to a number make one malformed literal (`9lives`, `1_`, `0b12`),
  a keyword included (`1if` is an error, never `1`, `if`); `1e` with no exponent
  digits is an error too, and so is a decimal `int` with a leading `0` unless all its
  digits are zeros (`010` is an error; `0`, `00`, `0.5`, `0e5` are fine). A leading
  `-` is the unary operator, never part of the number.
- Newlines end statements, except inside an unclosed `(`, `[`, or `{`, where lines
  join implicitly.
- A double-quoted string with `{expr}` holes lexes to an interpolated string
  token: each hole is found on the same physical line (matching nested `{ }` and
  skipping nested string literals) and lexed into its own token stream, which the
  parser reads as a full expression. `\{` escapes a literal brace; an empty or
  unclosed hole is a lex error. The recognized escapes are `\n \t \r \0 \" \\ \{
  \} \xNN \u{…}` (`\xNN` is two hex digits `00`–`7f`; `\u{…}` is 1–6 hex naming a
  Unicode scalar); any other `\c` is a lex error.
- A hole's expression ends at the first `:` outside brackets and nested strings;
  the text from there to the hole's closing `}` is its format spec, checked against

  ```
  spec      = [ [ fill ] align ] [ sign ] [ "0" ] [ width ] [ grouping ]
              [ "." , digits ] [ type ] ;
  align     = "<" | ">" | "^" ;
  sign      = "+" | "-" | " " ;
  grouping  = "," | "_" ;
  type      = "f" | "e" | "%" | "x" | "X" | "o" | "b" ;
  ```

  where `fill` is any character but `{` and `}`, and `width` and the precision
  are at most 65535. A precision needs `f`, `e`, or `%`, and `,` cannot go with
  `x X o b`.
- `r` directly followed by `"` starts a raw string: every character up to the
  next `"` on the line is its text, with no escapes and no holes. (`r` alone is
  an ordinary name.)
- `"""` (or `r"""`) with nothing after it on its line opens a multiline
  string. Its content lines are read verbatim (no indentation tokens, no comments)
  until a line whose first non-blank characters are `"""`; lexing goes on
  after that `"""`, inside the same logical line. The closing line's indentation
  is removed from every content line, and the lines join with `\n`. Each content
  line reads escapes and holes as a normal string does (a raw one reads none);
  a `\` ending a content line is an error.
