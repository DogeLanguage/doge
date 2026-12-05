'use strict';

// Rainbow tokenizer for Doge source. Pure (no vscode dependency) so it can be
// unit-tested with `node --test`. It walks the document top-to-bottom, forms a
// "group" for each doge-speak statement (a keyword plus the names bound to it),
// and hands each group the next colour of an 8-step rainbow. Sequential cycling
// means adjacent groups never share a colour, so a file reads as scattered
// doge-meme text rather than one colour per keyword.
//
// A name carries its group's colour to every later *use*: the first binding of a
// name (`such age`, `so nerd`, `much a`, `oh no err`, a `for` loop variable, …)
// records its colour, and every bare reference to that name is painted the same
// colour instead of the theme default, so an identifier reads consistently
// wherever it appears.
//
// The doge keyword set mirrors crates/doge-compiler/src/keywords.rs (`lookup`).
// Universal keywords (if/for/in/return/...) and literals (true/false/none) are
// themselves NOT rainbow-coloured; the TextMate grammar themes those, so the
// rainbow stays exclusively doge-speak. The one identifier a universal keyword
// binds is the exception: a `for` loop variable joins the rainbow so it and its
// uses in the body read as one colour. The `editor_keywords_match` guard
// (crates/doge-guards/tests/docs_contract.rs) holds these sets to keywords.rs.

const PALETTE_SIZE = 8;

// Doge keywords that stand alone as their own group.
const KEYWORD_ALONE = new Set(['bark', 'wow', 'pls', 'anyway', 'bonk', 'bork', 'amaze']);

// A keyword followed by a single bound name: `so nerd`, `such age`,
// `many Shibe`, `very age`.
const KEYWORD_WITH_NAME = new Set(['so', 'such', 'many', 'very']);

// Every reserved word, so a group never swallows a following keyword as if it
// were a bound name (highlighting stays sane on syntactically invalid input).
const RESERVED = new Set([
  'pls', 'anyway', 'bork', 'bonk', 'bark', 'amaze', 'wow', 'such', 'much', 'many', 'so', 'aka',
  'very', 'super', 'oh', 'no',
  'if', 'elif', 'else', 'for', 'while', 'in', 'return', 'continue',
  'and', 'or', 'not', 'true', 'false', 'none',
  'def', 'class',
]);

function isIdentStart(ch) {
  return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || ch === '_';
}

function isDigit(ch) {
  return ch >= '0' && ch <= '9';
}

function isIdentPart(ch) {
  return isIdentStart(ch) || isDigit(ch);
}

// Just past `digit { [ "_" ] digit }` from `i`, for `isDigitOf` one base's digits.
function digitsEnd(line, i, isDigitOf) {
  while (i < line.length) {
    if (isDigitOf(line[i])) {
      i++;
    } else if (line[i] === '_' && isDigitOf(line[i + 1] || '')) {
      i += 2;
    } else {
      break;
    }
  }
  return i;
}

const BASE_DIGITS = {
  x: (ch) => /^[0-9a-fA-F]$/.test(ch),
  o: (ch) => ch >= '0' && ch <= '7',
  b: (ch) => ch === '0' || ch === '1',
};

// Just past the number starting at `i`, as the compiler's `lex_number` reads it:
// `0x`/`0o`/`0b` and digits of that base, or digits with a fraction (only when a
// digit follows the `.`) and an exponent (only when digits follow the `e`/`E` and
// its sign), `_` between digits. Name characters glued on stay in the token, as
// the compiler reads them as one malformed literal, unless they spell a keyword
// (`1else` is `1` then `else`).
function numberEnd(line, i) {
  const base = line[i] === '0' && BASE_DIGITS[(line[i + 1] || '').toLowerCase()];
  if (base) {
    const first = line[i + 2] === '_' ? i + 3 : i + 2;
    i = base(line[first] || '') ? digitsEnd(line, first, base) : i + 2;
  } else {
    i = digitsEnd(line, i, isDigit);
    if (line[i] === '.' && isDigit(line[i + 1] || '')) {
      i = digitsEnd(line, i + 1, isDigit);
    }
    if (line[i] === 'e' || line[i] === 'E') {
      const signed = line[i + 1] === '+' || line[i + 1] === '-';
      const digitsAt = signed ? i + 2 : i + 1;
      if (isDigit(line[digitsAt] || '')) {
        i = digitsEnd(line, digitsAt, isDigit);
      }
    }
  }
  let end = i;
  while (end < line.length && isIdentPart(line[end])) end++;
  const glued = line.slice(i, end);
  return glued && !(RESERVED.has(glued) && glued !== 'oh' && glued !== 'no') ? end : i;
}

const TRIPLE_QUOTE = '"""';

// The index just past the string literal whose opening quote is at `i`. A raw
// string (`r"…"`, `raw`) has no escapes. A `"""` with nothing after it on its
// line opens a multiline string: `state.multiline` records it, and the rest of
// the line is its content.
function stringEnd(line, i, raw, state) {
  if (line.startsWith(TRIPLE_QUOTE, i)) {
    const after = i + TRIPLE_QUOTE.length;
    if (line.slice(after).trim() === '') {
      state.multiline = true;
      return line.length;
    }
    const close = line.indexOf(TRIPLE_QUOTE, after);
    return close === -1 ? line.length : close + TRIPLE_QUOTE.length;
  }
  let j = i + 1;
  while (j < line.length) {
    if (line[j] === '\\' && !raw) {
      j += 2;
      continue;
    }
    if (line[j] === '{' && !raw) {
      j = holeEnd(line, j + 1, state);
      continue;
    }
    if (line[j] === '"') {
      return j + 1;
    }
    j++;
  }
  return j;
}

// The index just past the `}` that closes the interpolation hole starting at `i`. A hole
// holds an expression, so it may nest braces and whole strings of its own.
function holeEnd(line, i, state) {
  let depth = 0;
  let j = i;
  while (j < line.length) {
    const ch = line[j];
    if (ch === '"' || (ch === 'r' && line[j + 1] === '"' && !isIdentPart(line[j - 1] || ''))) {
      const raw = ch === 'r';
      j = stringEnd(line, raw ? j + 1 : j, raw, state);
      continue;
    }
    if (ch === '{') depth++;
    if (ch === '}') {
      if (depth === 0) return j + 1;
      depth--;
    }
    j++;
  }
  return j;
}

// Scan one line into tokens, skipping comments and string literals (their
// contents can contain keyword-looking text and `{expr}` interpolation holes,
// none of which should be rainbow-coloured). Each token is
// { start, length, text, kind } where kind is 'word' (identifier) or 'other'
// (a whole number, or a single operator/punctuation character, used only for
// grouping). A number is one token so its exponent never reads as a name.
// `state` carries an open multiline string from one line to the next: until a
// line that starts with the closing `"""`, a line is all string content.
function scanLine(line, state = { multiline: false }) {
  const tokens = [];
  const n = line.length;
  let i = 0;
  if (state.multiline) {
    const close = line.length - line.trimStart().length;
    if (!line.startsWith(TRIPLE_QUOTE, close)) {
      return tokens;
    }
    state.multiline = false;
    i = close + TRIPLE_QUOTE.length;
  }
  while (i < n) {
    const ch = line[i];
    if (ch === ' ' || ch === '\t' || ch === '\r') {
      i++;
      continue;
    }
    if (ch === '#') {
      break; // comment runs to end of line
    }
    if (ch === '"') {
      i = stringEnd(line, i, false, state);
      continue;
    }
    if (ch === 'r' && line[i + 1] === '"') {
      i = stringEnd(line, i + 1, true, state);
      continue;
    }
    if (isDigit(ch)) {
      const start = i;
      i = numberEnd(line, i);
      tokens.push({ start, length: i - start, text: line.slice(start, i), kind: 'other' });
      continue;
    }
    if (isIdentStart(ch)) {
      const start = i;
      i++;
      while (i < n && isIdentPart(line[i])) {
        i++;
      }
      tokens.push({ start, length: i - start, text: line.slice(start, i), kind: 'word' });
      continue;
    }
    tokens.push({ start: i, length: 1, text: ch, kind: 'other' });
    i++;
  }
  return tokens;
}

// Tokenize a whole document into rainbow tokens:
// [{ line, start, length, colorIndex }], colorIndex in 0..PALETTE_SIZE-1.
function tokenize(text) {
  const lines = text.split('\n');
  const flat = [];
  const state = { multiline: false };
  for (let ln = 0; ln < lines.length; ln++) {
    for (const tok of scanLine(lines[ln], state)) {
      flat.push({ ...tok, line: ln });
    }
  }

  const out = [];
  const emitted = new Set(); // flat indices already coloured in the group pass
  const defColor = new Map(); // name -> colour of the group that first bound it
  let color = 0;
  const emit = (idx, colorIndex = color % PALETTE_SIZE) => {
    const tok = flat[idx];
    out.push({ line: tok.line, start: tok.start, length: tok.length, colorIndex });
    emitted.add(idx);
  };
  // Colour a bound name with its group, and remember that colour so the name's
  // later uses reuse it. First binding wins if a name is bound more than once.
  const bind = (idx) => {
    emit(idx);
    const name = flat[idx].text;
    if (!defColor.has(name)) defColor.set(name, color % PALETTE_SIZE);
  };
  const isName = (tok) => tok && tok.kind === 'word' && !RESERVED.has(tok.text);
  const isComma = (tok) => tok && tok.kind === 'other' && tok.text === ',';
  const isMany = (tok) => tok && tok.kind === 'word' && tok.text === 'many';
  const opensArgument = (tok) => tok && tok.kind === 'other' && (tok.text === '(' || tok.text === ',');

  // Bind a comma-separated destructuring target list starting at index `i`
  // (`a, b` or `a, many rest`), painting each name (and the `many` collector) into
  // the current group. Returns the index just past the list. Shared by
  // `such`/`very` declarations and `for` headers.
  const bindTargetList = (i) => {
    while (true) {
      if (isMany(flat[i])) {
        emit(i); // the `many` collector keyword
        i++;
        if (isName(flat[i])) {
          bind(i);
          i++;
        }
        break;
      }
      if (!isName(flat[i])) break;
      bind(i);
      i++;
      if (isComma(flat[i])) {
        i++;
        continue;
      }
      break;
    }
    return i;
  };

  let i = 0;
  while (i < flat.length) {
    const tok = flat[i];
    if (tok.kind !== 'word') {
      i++;
      continue;
    }
    const word = tok.text;

    if (word === 'oh' && flat[i + 1] && flat[i + 1].kind === 'word' && flat[i + 1].text === 'no') {
      // `oh no <name>!` or a bare `oh no!`: colour both words plus any bound name.
      emit(i);
      emit(i + 1);
      i += 2;
      if (isName(flat[i])) {
        bind(i);
        i++;
      }
      color++;
      continue;
    }

    if (word === 'many' && opensArgument(flat[i - 1])) {
      // `f(many xs)`: a spread is its own group; the List it spreads is a use,
      // left for the use pass to paint with its own colour.
      emit(i);
      color++;
      i++;
      continue;
    }

    if (KEYWORD_WITH_NAME.has(word)) {
      emit(i);
      i++;
      // `such`/`very` may declare a destructuring target list (`such a, b = …`);
      // `so`/`many` bind a single name, and `so … aka alias` binds the alias.
      const isAka = (tok) => tok && tok.kind === 'word' && tok.text === 'aka';
      if (word === 'such' || word === 'very') {
        i = bindTargetList(i);
      } else if (word === 'so' && (isAka(flat[i]) || isAka(flat[i + 1]))) {
        if (!isAka(flat[i])) {
          emit(i);
          i++;
        }
        emit(i);
        i++;
        if (isName(flat[i])) {
          bind(i);
          i++;
        }
      } else if (isName(flat[i])) {
        bind(i);
        i++;
        // `many Child much Parent:`: `much` here introduces the parent class, not
        // a parameter list. The parent is a *use* of an existing class name, so it
        // joins the object group's `much` keyword but is left for the use pass to
        // paint with that class's own colour (and never bound as a new name).
        if (word === 'many' && flat[i] && flat[i].kind === 'word' && flat[i].text === 'much') {
          emit(i);
          i++;
          if (isName(flat[i])) {
            i++;
          }
        }
      }
      color++;
      continue;
    }

    if (word === 'much') {
      // `much a, b, many rest`: a function's or lambda's parameter list is one
      // group with the `much` keyword.
      emit(i);
      i = bindTargetList(i + 1);
      color++;
      continue;
    }

    if (KEYWORD_ALONE.has(word)) {
      emit(i);
      color++;
      i++;
      continue;
    }

    if (word === 'for') {
      // `for x in …:` / `for k, v in …:`: `for` and `in` stay theme keywords
      // (never emitted), but the loop variables join the rainbow. A fresh name
      // starts its own group so its uses in the body match; a name already bound
      // is left for the use pass, which repaints it with the colour it has.
      i++;
      let bound = false;
      while (true) {
        let collector = false;
        if (isMany(flat[i])) {
          emit(i);
          i++;
          collector = true;
        }
        if (!isName(flat[i])) break;
        if (!defColor.has(flat[i].text)) {
          bind(i);
          bound = true;
        }
        i++;
        if (!collector && isComma(flat[i])) {
          i++;
          continue;
        }
        break;
      }
      if (bound) {
        color++;
      }
      continue;
    }

    i++;
  }

  // Second pass: paint every bare use of a bound name with its definition
  // colour. Names never bound by doge-speak (loop vars, undeclared identifiers)
  // stay absent from defColor and keep the theme default.
  for (let j = 0; j < flat.length; j++) {
    if (emitted.has(j) || !isName(flat[j])) {
      continue;
    }
    const colorIndex = defColor.get(flat[j].text);
    if (colorIndex !== undefined) {
      emit(j, colorIndex);
    }
  }

  // The use pass appends out-of-order tokens; VS Code's builder needs ascending
  // (line, start) positions.
  out.sort((a, b) => a.line - b.line || a.start - b.start);
  return out;
}

module.exports = { tokenize, scanLine, PALETTE_SIZE };
