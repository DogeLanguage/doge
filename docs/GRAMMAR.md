# Doge Grammar

The complete grammar of Doge, in ISO EBNF. The parser is hand-written recursive descent
(contextual keywords demand it); this grammar is the reference it follows. For what each
construct means see [SYNTAX.md](SYNTAX.md).

Notation: `=` defines a rule and `;` ends it, `,` is sequence, `|` alternative, `[ … ]`
optional, `{ … }` zero or more, `( … )` grouping, `-` "except", `"…"` or `'…'` a literal
terminal, `? … ?` a character class described in words, and `(* … *)` a comment. Names in
capitals are tokens, defined in §1; lower-case names are syntax rules, defined in §2. Every
name used in a rule is defined in this file and reachable from `script`, and every keyword
appears in it (guard `grammar_is_complete`, `crates/doge-guards/tests/docs_contract/`).

## 1. Lexical structure

### Source text and lines

A script is UTF-8 text. Lines end with `\n` or `\r\n`. Characters outside ASCII may appear
only inside strings and comments: identifiers and operators are ASCII, and any other character
outside a string or comment is a compile error (`E0101`).

A `#` outside a string starts a comment that runs to the end of the line. Inside a string,
including inside a `{…}` hole, `#` is text.

A **logical line** is one or more physical lines. It ends with a `NEWLINE` token at the end
of a physical line, unless a `(`, `[`, or `{` is still open, or a multiline string is: then
the next physical line continues it (implicit joining), and that line's indentation does not
count. There is no backslash continuation. A line holding only spaces and tabs, or only a
comment, is skipped entirely, so it never produces `NEWLINE`, `INDENT`, or `DEDENT`. A `;` never separates
statements: it is a compile error (`E0213`) whose fix puts each statement on its own line.

**Indentation.** The leading spaces of a logical line's first physical line are its
indentation. The lexer keeps a stack of indentation widths, starting at 0. A line indented
deeper than the top of the stack pushes its width and emits `INDENT`; a line indented less pops
every deeper width, emitting one `DEDENT` per pop, and must then match a width on the stack
exactly (`E0103` otherwise). At the end of the file every open width is closed with a `DEDENT`.
Indentation is spaces only: a tab in a code line's leading whitespace is a compile error
(`E0102`); a tab on a blank or comment-only line is harmless.

```ebnf
NEWLINE = ? the end of a logical line ? ;
INDENT  = ? a logical line indented deeper than the line before it ? ;
DEDENT  = ? a logical line indented less, once per closed indentation level ? ;
```

### Identifiers and keywords

```ebnf
IDENT   = word - keyword ;
word    = ( letter | "_" ) , { letter | dec_digit | "_" } ;
letter  = ? an ASCII letter, "a" to "z" or "A" to "Z" ? ;
keyword = "amaze" | "aka" | "and" | "anyway" | "bark" | "bonk" | "bork"
        | "continue" | "elif" | "else" | "false" | "for" | "if" | "in"
        | "many" | "much" | "none" | "not" | "or" | "pls" | "return" | "so"
        | "such" | "super" | "true" | "very" | "while" | "wow"
        | "def" | "class" ;        (* reserved: never valid, answered with a hint *)
```

A word is read as far as it goes (longest match), then looked up in the keyword table
(`crates/doge-compiler/src/keywords.rs`, the only keyword list). Names are case-sensitive, so
`Wow` is a name. `def` and `class` are reserved so that the parser can answer another
language's habit with the Doge spelling (`E0204`). `oh` followed on the same line by one or
more spaces and the whole word `no` lexes as the single keyword token `"oh no"`, used in §2;
`oh` or `no` alone is an ordinary name. A name may be a builtin's (with a
warning, [SYNTAX.md](SYNTAX.md) §3) but never a keyword.

### Numbers

```ebnf
INT        = dec_digits
           | "0" , ( "x" | "X" ) , [ "_" ] , hex_digits
           | "0" , ( "o" | "O" ) , [ "_" ] , oct_digits
           | "0" , ( "b" | "B" ) , [ "_" ] , bin_digits ;
FLOAT      = dec_digits , ( "." , dec_digits , [ exponent ] | exponent ) ;
exponent   = ( "e" | "E" ) , [ "+" | "-" ] , dec_digits ;
dec_digits = dec_digit , { [ "_" ] , dec_digit } ;
hex_digits = hex_digit , { [ "_" ] , hex_digit } ;
oct_digits = oct_digit , { [ "_" ] , oct_digit } ;
bin_digits = bin_digit , { [ "_" ] , bin_digit } ;
dec_digit  = ? "0" to "9" ? ;
hex_digit  = dec_digit | ? "a" to "f" or "A" to "F" ? ;
oct_digit  = ? "0" to "7" ? ;
bin_digit  = "0" | "1" ;
```

A number has no sign: a leading `-` is the unary operator. A `.` is a decimal point only when
a digit follows it, so `1.foo` is `1`, `.`, `foo`; `.5` and `1.` are not numbers (write `0.5`
and `1.0`). These are compile errors:

- name characters glued to a number, a keyword included: `9lives`, `0b12`, `1if` (write
  `1 if`), and a stray `_`: `1_`, `1__0`, `0x_`; a base prefix with no digits, `0x` (`E0112`);
- an exponent with no digits, `1e` (`E0113`);
- a decimal Int with a leading `0`, unless all its digits are zeros: `010` is an error naming
  both readings, `0o10` and `10`, while `0`, `00`, `0.5`, and `0e5` are fine (`E0114`);
- a Float literal past the largest Float, `1e400` (`E0111`); one too small for a Float
  (`1e-400`) is `0.0`.

An Int literal of any size is exact ([SYNTAX.md](SYNTAX.md) §3).

### Strings

```ebnf
STRING        = plain_string | raw_string | multiline ;   (* without a hole *)
INTERP_STRING = plain_string | multiline ;                (* with at least one hole *)
plain_string  = '"' , { string_char | escape | hole } , '"' ;
string_char   = ? any character but '"', "\", "{", and a line end ? ;
escape        = "\" , ( "n" | "t" | "r" | "0" | '"' | "\" | "{" | "}"
                      | "x" , hex_digit , hex_digit
                      | "u{" , hex_digit , [ hex_digit ] , [ hex_digit ] , [ hex_digit ]
                        , [ hex_digit ] , [ hex_digit ] , "}" ) ;
hole          = "{" , expr , [ ":" , format_spec ] , "}" ;
raw_string    = "r" , '"' , { ? any character but '"' and a line end ? } , '"' ;
multiline     = [ "r" ] , '"""' , ? the end of the line ? , { content_line } , closing ;
content_line  = ? one whole line, read verbatim ? ;
closing       = ? a line whose first non-space characters are three double quotes ? ;
```

- Only double quotes delimit a string; a `'` is a compile error (`E0101`), and so is a string
  left open at the end of its line (`E0105`).
- `\xNN` names an ASCII character, `00` to `7f` (`E0107` otherwise); `\u{…}` names a Unicode
  scalar with 1 to 6 hex digits (`E0108`). Any other `\` sequence is `E0106`.
- A string with a hole is an interpolated string. Each hole lies on one physical line; the
  lexer finds its end by matching nested brackets and skipping nested strings, then lexes the
  hole's text as its own token stream, read as a full `expr`. `\{` is a literal brace; an
  empty hole is `E0109` and an unclosed one `E0110`. A hole's expression ends at the first `:`
  outside brackets and nested strings; the text from there to the hole's `}` is its format
  spec.
- `r` directly followed by `"` starts a raw string: every character up to the next `"` on the
  line is its text, with no escapes and no holes. `r` alone is an ordinary name.
- `"""` (or `r"""`) with nothing after it on its line opens a multiline string (`E0115`
  otherwise). Its content lines are read verbatim, with no indentation tokens and no comments,
  until a line whose first non-space characters are `"""`; lexing goes on after that `"""`,
  inside the same logical line. The closing line's indentation is removed from every content
  line (a content line indented less is `E0116`), and the lines join with `\n`. Each content
  line reads escapes and holes as a plain string does (a raw one reads none); a `\` ending a
  content line is an error.

A format spec is fixed text, checked at compile time (`E0117` to `E0121`):

```ebnf
format_spec = [ [ fill ] , align ] , [ sign ] , [ "0" ] , [ width ] , [ grouping ]
            , [ "." , dec_digit , { dec_digit } ] , [ spec_type ] ;
fill        = ? any character but "{" and "}" ? ;
align       = "<" | ">" | "^" ;
sign        = "+" | "-" | " " ;
width       = dec_digit , { dec_digit } ;
grouping    = "," | "_" ;
spec_type   = "f" | "e" | "%" | "x" | "X" | "o" | "b" ;
```

The width and the precision (after `.`) are at most 65535; a precision needs `f`, `e`, or
`%`, and `,` cannot go with `x X o b`.

### Operators and punctuation

```text
+  -  *  /  //  %  **  ~  &  |  ^  <<  >>
== !=  <  <=  >  >=
=  +=  -=  *=  /=  //=  %=  **=  &=  |=  ^=  <<=  >>=
(  )  [  ]  {  }  ,  :  .  !
```

Operators lex longest match first, so `**=` beats `**` beats `*`, and `<<` beats `<`. Another
language's spelling (`&&`, `||`, a prefix `!`, `else if`) is answered with a fix that writes
the Doge word (`E0213`).

## 2. Syntax

### Statements

```ebnf
script        = { statement } , "wow" , [ NEWLINE ] ;   (* nothing may follow: E0203 *)
statement     = simple_stmt , NEWLINE | compound_stmt ;
simple_stmt   = decl | const | import | assign | bark | bonk | amaze | return
              | "bork" | "continue" | expr_stmt ;
compound_stmt = func_def | obj_def | if_stmt | for_stmt | while_stmt | pls ;

decl          = "such" , names , "=" , rhs ;
const         = "so" , IDENT , "=" , expr ;
import        = "so" , ( IDENT | STRING ) , [ "aka" , IDENT ] ;
assign        = [ "very" ] , ( target , augop , expr
                             | targets , "=" , rhs ) ;
augop         = "+=" | "-=" | "*=" | "/=" | "//=" | "%=" | "**="
              | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
names         = IDENT , { "," , IDENT } , [ "," , "many" , IDENT ] ;
targets       = target , { "," , target } , [ "," , "many" , target ] ;
target        = postfix ;           (* a name, an item xs[i], or a field obj.f *)
rhs           = expr , { "," , expr } ;
bark          = "bark" , expr ;
bonk          = "bonk" , expr ;
amaze         = "amaze" , expr , [ "," , expr ] ;
return        = "return" , [ expr ] ;
expr_stmt     = expr ;

func_def      = "such" , IDENT , [ "much" , params ] , ":" , block , "wow" , NEWLINE ;
params        = param , { "," , param } , [ "," , "many" , IDENT ]
              | "many" , IDENT ;
param         = IDENT , [ "=" , literal ] ;
literal       = [ "-" ] , ( INT | FLOAT ) | STRING | "true" | "false" | "none"
              | "[" , [ literal , { "," , literal } , [ "," ] ] , "]"
              | "{" , [ literal , ":" , literal , { "," , literal , ":" , literal } , [ "," ] ] , "}"
              | "{" , literal , { "," , literal } , [ "," ] , "}" ;

obj_def       = "many" , IDENT , [ "much" , IDENT , [ "." , IDENT ] ] , ":"
              , ( NEWLINE | obj_body ) , "wow" , NEWLINE ;
obj_body      = NEWLINE , INDENT , obj_member , { obj_member } , DEDENT ;
obj_member    = func_def | const , NEWLINE ;

if_stmt       = "if" , expr , ":" , block
              , { "elif" , expr , ":" , block }
              , [ "else" , ":" , block ] ;
for_stmt      = "for" , names , "in" , expr , ":" , block ;
while_stmt    = "while" , expr , ":" , block ;
pls           = "pls" , block , ( catch , [ cleanup ] | cleanup ) ;   (* E0220 alone *)
catch         = "oh no" , [ IDENT ] , "!" , block ;   (* a bare "oh no!" binds nothing *)
cleanup       = "anyway" , block ;
block         = NEWLINE , INDENT , statement , { statement } , DEDENT ;
```

A few rules hold beyond the grammar, each with its own code: a statement is complete on its
line, so `such z = 1, 2` with one target is `E0210`; an augmented assignment has one target
(`E0209`), and every `target` is a name, an item, or a field (`E0208`); required parameters
precede defaulted ones (`E0402`) and a `many` parameter is last (`E0403`); an import or a
`many` definition sits only at a file's top level (`E0608`, `E0508`), and an object body holds
only methods and constants (`E0507`); `return` belongs in a function (`E0308`), `bork` and
`continue` in a loop (`E0309`, `E0310`); an import path is a plain string, without holes
(`E0610`).

### Expressions

Loosest to tightest:

```ebnf
expr       = ternary ;
ternary    = or_expr , [ "if" , or_expr , "else" , ternary ] ;   (* right-associative *)
or_expr    = and_expr , { "or" , and_expr } ;
and_expr   = not_expr , { "and" , not_expr } ;
not_expr   = "not" , not_expr | comparison ;
comparison = bit_or , [ compare_op , bit_or ] ;                  (* never chains *)
compare_op = "==" | "!=" | "<" | "<=" | ">" | ">=" | "in" | "not" , "in" ;
bit_or     = bit_xor , { "|" , bit_xor } ;
bit_xor    = bit_and , { "^" , bit_and } ;
bit_and    = shift , { "&" , shift } ;
shift      = sum , { ( "<<" | ">>" ) , sum } ;
sum        = term , { ( "+" | "-" ) , term } ;
term       = unary , { ( "*" | "/" | "//" | "%" ) , unary } ;
unary      = ( "-" | "~" ) , unary | power ;
power      = postfix , [ "**" , unary ] ;                        (* right-associative *)
postfix    = primary , { call | "[" , subscript , "]" | "." , IDENT } ;
call       = "(" , [ call_args ] , ")" ;
call_args  = arg , { "," , arg } , [ "," ] ;
arg        = expr | "many" , expr | IDENT , "=" , expr ;
subscript  = expr | [ expr ] , ":" , [ expr ] , [ ":" , [ expr ] ] ;

primary    = INT | FLOAT | STRING | INTERP_STRING | "true" | "false" | "none" | IDENT
           | super_call | "(" , expr , ")" | lambda
           | list | dict | set | list_comp | dict_comp | set_comp ;
super_call = "super" , "." , IDENT , call ;
lambda     = "much" , [ params ] , ":" , expr ;                  (* the body is greedy *)
list       = "[" , [ expr , { "," , expr } , [ "," ] ] , "]" ;
dict       = "{" , [ entry , { "," , entry } , [ "," ] ] , "}" ;
entry      = expr , ":" , expr ;
set        = "{" , expr , { "," , expr } , [ "," ] , "}" ;
list_comp  = "[" , expr , comp_for , { comp_for | comp_if } , "]" ;
dict_comp  = "{" , entry , comp_for , { comp_for | comp_if } , "}" ;
set_comp   = "{" , expr , comp_for , { comp_for | comp_if } , "}" ;
comp_for   = "for" , names , "in" , or_expr ;
comp_if    = "if" , or_expr ;
```

`**` binds tighter than a unary minus on its left, but its exponent is a full `unary`, so
`-2 ** 2` is `-(2 ** 2)` and `2 ** -1` parses. The bitwise levels sit between the comparisons
and `+`/`-`. `not` binds looser than a comparison, so `not x in xs` is `not (x in xs)`. A
comparison does not chain: `1 < x < 10` is `E0205`, whose fix writes `1 < x and x < 10`. A
ternary needs its `else` (`E0206`).

## 3. Disambiguation

The parser decides each of these with one or two tokens of lookahead.

- `such IDENT =` is a variable declaration; `such IDENT :` or `such IDENT much …` is a
  function definition. A `such` or `for` header with a comma-separated name list is always a
  destructuring binding (a function or object header has a single name), so `=` and values,
  or `in`, must follow.
- `so IDENT =` is a constant; `so IDENT` followed by a line end or `aka` is an import, and
  `so STRING` a string-path import; `aka IDENT` names what the import binds (`E0223` when the
  name is missing). An import `so IDENT` resolves to a built-in module, then a declared
  dependency of the importing file's project, then the user module `IDENT.doge` next to the
  importing file; `so "sub/dir/NAME.doge"` names a module by a `/`-separated path relative to
  the importing file and binds `NAME` ([SYNTAX.md](SYNTAX.md) §9,
  [PACKAGING.md](PACKAGING.md)).
- `many IDENT :` at the start of a statement is an object definition, and `many IDENT much
  IDENT :` inherits, the second name being the parent class; `much MODULE . IDENT` names a
  class of an imported module. A `wow` on the line right after the header ends an empty body.
- `much` introduces a function's parameters after `such NAME`, or a parent class after an
  object's `many NAME`; where an expression starts, it begins a lambda, whose parameters end
  at the `:` (`E0216` when it is missing). A lambda's body is one expression, never a
  statement (`E0215`), and it is greedy: it takes everything up to the end of the enclosing
  expression.
- `many` also marks the trailing variadic parameter (`much host, many guests`), the trailing
  collector of a destructuring target list (`such a, many rest = xs`, `for k, many rest in
  …:`), and a spread argument in a call (`f(many xs)`). As a collector it must be the last
  target. `many` where an expression starts outside a call's arguments is `E0218`.
- Inside a call's parentheses, `IDENT =` begins a keyword argument. Every keyword argument
  follows all positional arguments and spreads (`E0405`), and each name is given once
  (`E0406`).
- `{` then `}` is an empty Dict. Otherwise the token after the first item decides: `:` makes
  a Dict and anything else a Set; an item of the other form later in the same literal is
  `E0214`.
- Inside `[ … ]` or `{ … }`, a `for` right after the first item (or the first `key: value`)
  makes a comprehension. Its iterables and filters are `or_expr`, so the next `if` is a filter
  and a `for` starts another clause; a filter before the first `for` is `E0217`.
- Inside `[ … ]` after a value, a `:` makes a slice; each of its three parts is optional
  (`xs[:2]`, `xs[::-1]`).
- `super` appears only as `super.method(…)` inside a method body, never as a bare value or a
  field access.
- `pls`, `anyway`, and `oh no …!` open their blocks without a `:` (`E0222` for `anyway:`);
  `if`, `elif`, `else`, `for`, `while`, and every `such`/`many` header end in `:`. A block
  must follow on the next line, indented (`E0207`).
- Brackets, blocks, and chains like `- - x` nest at most 200 levels deep (`E0212`).
