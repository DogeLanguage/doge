'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { tokenize, scanLine, PALETTE_SIZE } = require('../tokenizer');

// Collect the colours assigned to each identifier/keyword by (line, text),
// keyed for easy assertions. Returns a map text -> array of colorIndex in
// document order.
function coloursByText(src) {
  const lines = src.split('\n');
  const map = new Map();
  for (const t of tokenize(src)) {
    const text = lines[t.line].slice(t.start, t.start + t.length);
    if (!map.has(text)) map.set(text, []);
    map.get(text).push(t.colorIndex);
  }
  return map;
}

test('`so … aka alias` binds the alias in the import group', () => {
  const c = coloursByText('so nerd aka n\nso "lib/x.doge" aka x\nbark n.sqrt(x.y)');
  const group = c.get('so')[0];
  assert.equal(c.get('nerd')[0], group, 'the module name joins the group');
  assert.equal(c.get('aka')[0], group, 'aka joins the group');
  assert.equal(c.get('n')[0], group, 'the alias is bound by the group');
  assert.equal(c.get('n')[1], group, 'a use of the alias reuses its colour');
  assert.equal(c.get('x')[0], c.get('so')[1], 'a path import binds its alias');
});

test('a keyword and its bound name share one colour', () => {
  const c = coloursByText('such age = 7\nwow');
  assert.deepEqual(c.get('such'), c.get('age'));
});

test('successive groups cycle to different colours', () => {
  const toks = tokenize('such a = 1\nsuch b = 2\nwow');
  // three groups: `such a`, `such b`, `wow` → colours 0, 1, 2
  const colours = [...new Set(toks.map((t) => t.colorIndex))];
  assert.deepEqual(colours, [0, 1, 2]);
});

test('`such name` and `much params` are adjacent but distinct groups', () => {
  const c = coloursByText('such greet much a, b:\n    bark "hi"\nwow');
  const suchColour = c.get('such')[0];
  const greetColour = c.get('greet')[0];
  const muchColour = c.get('much')[0];
  const aColour = c.get('a')[0];
  const bColour = c.get('b')[0];
  assert.equal(suchColour, greetColour, 'such + greet share a colour');
  assert.equal(muchColour, aColour, 'much + a share a colour');
  assert.equal(aColour, bColour, 'both params share the much colour');
  assert.notEqual(suchColour, muchColour, 'the two groups differ');
});

test('`oh no err!` fuses the compound keyword with the bound name', () => {
  const c = coloursByText('pls\n    x()\noh no err!\n    bark err');
  const ohColour = c.get('oh')[0];
  assert.equal(c.get('no')[0], ohColour, 'oh + no share a colour');
  assert.equal(c.get('err')[0], ohColour, 'the bound name joins the group');
});

test('a bare `oh no!` and `anyway` are keyword groups of their own', () => {
  const c = coloursByText('pls\n    x()\noh no!\n    bark 1\nanyway\n    bark 2');
  assert.equal(c.get('no')[0], c.get('oh')[0], 'oh + no share a colour');
  assert.ok(c.has('anyway'), 'anyway is coloured');
  assert.notEqual(c.get('anyway')[0], c.get('oh')[0], 'anyway starts a fresh group');
});

test('`amaze` is its own group and its asserted name reuses that colour', () => {
  const c = coloursByText('such age = 7\namaze age\nwow');
  const suchColour = c.get('such')[0];
  const amazeColour = c.get('amaze')[0];
  assert.notEqual(amazeColour, suchColour, 'amaze starts a fresh group');
  assert.equal(c.get('age')[1], suchColour, 'the asserted name keeps its definition colour');
});

test('strings and comments are never coloured', () => {
  const toks = tokenize('bark "such wow much bark"  # such comment\nwow');
  // Only the two `bark`/`wow` keywords outside the string/comment are coloured.
  // The `such`/`much`/`bark` INSIDE the string and comment must not appear.
  assert.equal(toks.length, 2);
});

test('`so` groups both an import and a constant', () => {
  const c = coloursByText('so nerd\nso PI = 3.14\nwow');
  assert.deepEqual(c.get('so'), [0, 1], 'two separate so-groups cycle');
  assert.equal(c.get('nerd')[0], 0);
  assert.equal(c.get('PI')[0], 1);
});

test('a used variable reuses its definition colour', () => {
  const c = coloursByText('such age = 7\nbark age\nwow');
  const defColour = c.get('such')[0];
  assert.deepEqual(c.get('age'), [defColour, defColour], 'binding and use share the colour');
});

test('a called function reuses its definition colour', () => {
  const c = coloursByText('such greet much x:\n    bark x\nwow\ngreet(1)');
  const defColour = c.get('greet')[0];
  assert.equal(c.get('greet')[1], defColour, 'the call site matches the definition');
});

test('an imported name reuses its import colour', () => {
  const c = coloursByText('so nerd\nbark nerd(7)');
  assert.deepEqual(c.get('nerd'), [0, 0], 'import and use both colour 0');
});

test('an undeclared identifier used in an expression stays uncoloured', () => {
  const c = coloursByText('such age = other + 1\nwow');
  assert.equal(c.get('other'), undefined, 'a name never bound gets no token');
});

test('tokens stay sorted by (line, start) after the use pass', () => {
  const toks = tokenize('such age = 7\nbark age\nwow');
  for (let i = 1; i < toks.length; i++) {
    const prev = toks[i - 1];
    const cur = toks[i];
    assert.ok(
      cur.line > prev.line || (cur.line === prev.line && cur.start >= prev.start),
      'tokens are in ascending document order'
    );
  }
});

test('universal keywords and literals are not themselves rainbow-coloured', () => {
  // `for`/`in`/`if`/`return`/`none` never get a token; only the loop variable
  // `x` (a fresh binding) and its use in the body do.
  const c = coloursByText('for x in xs:\n    if x:\n        return none');
  assert.equal(c.get('for'), undefined);
  assert.equal(c.get('in'), undefined);
  assert.equal(c.get('if'), undefined);
  assert.equal(c.get('return'), undefined);
  assert.equal(c.get('none'), undefined);
  // `xs` is never bound, so it stays the theme default (no token).
  assert.equal(c.get('xs'), undefined);
});

test('a for-loop variable and its body uses share one fresh colour', () => {
  const c = coloursByText('for item in items:\n    bark item\nwow');
  const varColour = c.get('item')[0];
  assert.equal(c.get('item')[1], varColour, 'the body use matches the binding');
});

test('a for-loop variable reuses an already-declared name colour', () => {
  const c = coloursByText('such item = 1\nfor item in items:\n    bark item\nwow');
  const declColour = c.get('such')[0];
  // Every `item` (the declaration, the loop header, and the body use) is the
  // colour the `such` binding first gave it.
  for (const colour of c.get('item')) {
    assert.equal(colour, declColour);
  }
});

test('a destructuring declaration paints every target name', () => {
  const c = coloursByText('such a, b, many rest = xs\nwow');
  const suchColour = c.get('such')[0];
  // Each leading name, the `many` collector keyword, and the collector name all
  // join the one `such` group.
  assert.equal(c.get('a')[0], suchColour, 'a joins the group');
  assert.equal(c.get('b')[0], suchColour, 'b joins the group');
  assert.equal(c.get('many')[0], suchColour, 'the collector keyword joins');
  assert.equal(c.get('rest')[0], suchColour, 'the collector name joins');
});

test('a for-loop paints every destructuring variable', () => {
  const c = coloursByText('for k, v in d:\n    bark k\n    bark v\nwow');
  const kColour = c.get('k')[0];
  assert.equal(c.get('v')[0], kColour, 'both loop variables share the group');
  assert.equal(c.get('k')[1], kColour, 'the body use of k matches');
  assert.equal(c.get('v')[1], kColour, 'the body use of v matches');
});

test('colour indices stay within the palette', () => {
  const many = Array.from({ length: 30 }, (_, i) => `such v${i} = ${i}`).join('\n');
  for (const t of tokenize(many)) {
    assert.ok(t.colorIndex >= 0 && t.colorIndex < PALETTE_SIZE);
  }
});

test('scanLine skips comment tails', () => {
  const toks = scanLine('bark x # not scanned');
  assert.deepEqual(toks.map((t) => t.text), ['bark', 'x']);
});

test('a number is one token, so an exponent is never a name', () => {
  assert.deepEqual(
    scanLine('bark 1e5 + 2.5E-3 + 6.02e+23 + 7').map((t) => t.text),
    ['bark', '1e5', '+', '2.5E-3', '+', '6.02e+23', '+', '7'],
  );
  assert.deepEqual(
    scanLine('1.foo 1else 1e+').map((t) => t.text),
    ['1', '.', 'foo', '1', 'else', '1e', '+'],
  );
  assert.deepEqual(
    scanLine('bark 0xff + 0O17 + 0b1_0 + 1_000.5e1_0 + 0x').map((t) => t.text),
    ['bark', '0xff', '+', '0O17', '+', '0b1_0', '+', '1_000.5e1_0', '+', '0x'],
  );
  const glued = coloursByText('such lives = 1\nbark 9lives + lives\nwow');
  assert.equal(glued.get('lives').length, 2, 'the malformed 9lives paints no name');
  const c = coloursByText('such e5 = 1\nbark 1e5 + e5\nwow');
  assert.equal(c.get('e5').length, 2, 'only the name e5 is painted, not the 1e5 exponent');
});

test('super is not rainbow-coloured as a name', () => {
  // `super` is a keyword (themed by the TextMate grammar), never a bound name, so
  // the rainbow tokenizer leaves it (and the method after it) uncoloured.
  const c = coloursByText(
    'many Corgi much Shibe:\n    such go:\n        return super.speak()\n    wow\nwow\nwow'
  );
  assert.equal(c.get('super'), undefined, 'super gets no rainbow token');
  assert.equal(c.get('speak'), undefined, 'the parent method name gets no token');
});

test('the parent much keyword joins the many-child group', () => {
  const c = coloursByText('many Corgi much Shibe:\n    such go:\n        return 1\n    wow\nwow\nwow');
  const manyColour = c.get('many')[0];
  assert.equal(c.get('Corgi')[0], manyColour, 'the child name joins the many group');
  assert.equal(c.get('much')[0], manyColour, 'the parent much keyword joins the same group');
});

test('a parent class reuses the parent definition colour', () => {
  const c = coloursByText(
    'many Shibe:\n    such go:\n        return 1\n    wow\nwow\nmany Corgi much Shibe:\n    such go:\n        return 2\n    wow\nwow\nwow'
  );
  const shibeDef = c.get('Shibe')[0];
  // The `many Shibe` binding and the `much Shibe` parent use share one colour, so
  // the class name reads consistently; it is never re-bound as a new name.
  for (const colour of c.get('Shibe')) {
    assert.equal(colour, shibeDef);
  }
});

test('raw and multiline strings are skipped like any string', () => {
  assert.deepEqual(scanLine('bark r"C:\\" + such').map((t) => t.text), ['bark', '+', 'such']);
  const doc = 'such s = """\n    such wow bark\n    """.upper()\nbark s\nwow';
  const c = coloursByText(doc);
  assert.equal(c.get('such').length, 1, 'such inside the multiline string is text');
  assert.equal(c.get('bark').length, 1, 'bark inside the multiline string is text');
  assert.equal(c.get('s').length, 2, 'the binding and its use after the string');
  const raw = coloursByText('such p = r"""\n    bark\n    """\nbark p\nwow');
  assert.equal(raw.get('bark').length, 1, 'a raw multiline string is text too');
});

test('a lambda binds its parameters, a variadic one included, in the much group', () => {
  const c = coloursByText('such f = much x, many rest: x + len(rest)\nwow');
  const muchColour = c.get('much')[0];
  assert.equal(c.get('x')[0], muchColour);
  assert.equal(c.get('rest')[0], muchColour);
  assert.equal(c.get('x')[1], muchColour, 'a use repaints with the parameter colour');
});

test('a spread is its own group and leaves the spread List its own colour', () => {
  const c = coloursByText('such xs = [1]\nf(1, many xs)\nwow');
  const xsColour = c.get('xs')[0];
  assert.equal(c.get('xs')[1], xsColour, 'the spread List keeps its declaration colour');
  assert.notEqual(c.get('many')[0], xsColour);
});

test('a string ends after its holes, even when a hole holds a string or braces', () => {
  const words = (line) => scanLine(line).map((t) => t.text);
  assert.deepEqual(words('bark "{d["such"]} {"wow".upper()} {len({1, 2})}" + x'), ['bark', '+', 'x']);
  assert.deepEqual(words('bark "\\{ such } wow" + y'), ['bark', '+', 'y']);
  assert.deepEqual(words('bark r"{" + z'), ['bark', '+', 'z']);
});
