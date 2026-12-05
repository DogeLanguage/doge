'use strict';

// Regression tests for the TextMate grammar's non-rainbow scopes (builtins,
// `self`, and stdlib module members). The rainbow layer is covered by
// tokenizer.test.js; this file guards the lexical categories the grammar themes.
//
// The grammar's `match` patterns are Oniguruma, but the constructs the tested
// patterns use (\b, character classes, fixed-length lookbehind/ahead) are all
// valid JS RegExp too, so we compile each pattern with `new RegExp` and assert
// against lines drawn from examples/. Anchored `^(?:…)$`-free: we test that a
// pattern matches the intended token at the intended spot, not the whole line.

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const grammarPath = path.join(__dirname, '..', '..', 'syntaxes', 'doge.tmLanguage.json');
const grammar = JSON.parse(fs.readFileSync(grammarPath, 'utf8'));

// A pattern's `match` string, compiled to a global RegExp so we can find the
// token's offset within a line.
function pattern(name) {
  const src = grammar.repository[name].match;
  return new RegExp(src, 'g');
}

// The offset of the first match of `re` in `line`, or -1. `re` must be global.
function matchAt(re, line) {
  re.lastIndex = 0;
  const m = re.exec(line);
  return m ? m.index : -1;
}

test('builtins match at call sites', () => {
  const re = pattern('builtins');
  for (const line of ['len("x")', 'range(3)', 'dec("0.1")', 'bark str(age)', 'such n = int(x)', 'bark char(66)', 'bark sorted(xs, reverse = true)', 'if isa(k, Shibe):', 'bark type(x)']) {
    assert.notEqual(matchAt(re, line), -1, `should match a builtin in: ${line}`);
  }
});

test('builtins do not match a dot-prefixed member or a bare non-call use', () => {
  const re = pattern('builtins');
  assert.equal(matchAt(re, 'such x = dog.int'), -1, 'field named int is not the builtin');
  assert.equal(matchAt(re, 'such x = d.len'), -1, 'method named len is not the builtin');
  assert.equal(matchAt(re, 'such int = 3'), -1, 'bare int without a call is not the builtin');
  assert.equal(matchAt(re, 'bark nerd.min(1, 2)'), -1, 'module member min is not the builtin');
});

test('built-in error classes match as names, not as members or parts of a name', () => {
  const re = pattern('builtin-classes');
  for (const line of ['many Gone much Error:', 'if isa(err, KeyError):', 'bonk ValueError("bad")']) {
    assert.notEqual(matchAt(re, line), -1, `should match a built-in class in: ${line}`);
  }
  assert.equal(matchAt(re, 'bark err.Error'), -1, 'a member named Error is not the class');
  assert.equal(matchAt(re, 'many MyError:'), -1, 'a class name ending in Error is not the class');
});

test('self matches the receiver', () => {
  const re = pattern('self');
  assert.notEqual(matchAt(re, '        self.name = name'), -1);
  assert.equal(matchAt(re, 'such myself = 1'), -1, 'self is a whole word, not a substring');
});

test('modules match name plus member, capturing both', () => {
  const re = pattern('modules');
  for (const [line, mod, member] of [
    ['such text = fetch.read(path)', 'fetch', 'read'],
    ['bark strings.beeg(name)', 'strings', 'beeg'],
    ['such n = roll.int(1, 6)', 'roll', 'int'],
  ]) {
    re.lastIndex = 0;
    const m = re.exec(line);
    assert.ok(m, `should match a module call in: ${line}`);
    assert.equal(m[1], mod);
    assert.equal(m[2], member);
  }
});

test('roll.int is claimed by the module pattern, not the builtin pattern', () => {
  // `int` after a module dot must read as a module member, so the builtin
  // pattern (which forbids a preceding dot) must not fire on it.
  const line = 'such n = roll.int(1, 6)';
  const builtins = pattern('builtins');
  assert.equal(matchAt(builtins, line), -1, 'builtin must not match roll.int');
  const modules = pattern('modules');
  assert.notEqual(matchAt(modules, line), -1, 'module pattern must match roll.int');
});

test('numbers match whole, exponent included', () => {
  const re = pattern('numbers');
  for (const literal of [
    '7', '3.14', '1e300', '2.5e-3', '1E5', '6.02e+23',
    '0xff', '0XDead_Beef', '0o755', '0b1010', '0x_ff', '1_000_000', '0.000_1', '1e1_0',
  ]) {
    re.lastIndex = 0;
    const m = re.exec(`bark ${literal}`);
    assert.ok(m, `should match ${literal}`);
    assert.equal(m[0], literal);
  }
  assert.equal(matchAt(re, 'such e5 = x'), -1, 'a name is not a number');
});

test('grammar lists every stdlib module name', () => {
  // Mirror of crates/doge-compiler/src/stdlib.rs MODULES; keep in sync when a
  // module is added or removed.
  const expected = [
    'nerd', 'strings', 'hunt', 'fetch', 'env', 'howl',
    'json', 'dson', 'nap', 'pack', 'chase', 'roll',
  ];
  const src = grammar.repository.modules.match;
  for (const name of expected) {
    assert.ok(new RegExp(`\\b${name}\\b`).test(src), `module ${name} listed in grammar`);
  }
});

test('grammar lists every builtin name', () => {
  // Mirror of crates/doge-compiler/src/builtins.rs BUILTINS; keep in sync.
  const expected = ['len', 'str', 'int', 'float', 'bytes', 'dec', 'range', 'gib'];
  const src = grammar.repository.builtins.match;
  for (const name of expected) {
    assert.ok(new RegExp(`\\b${name}\\b`).test(src), `builtin ${name} listed in grammar`);
  }
});

test('raw, multiline, and format-spec scopes', () => {
  const strings = grammar.repository.strings.patterns;
  const byName = (name) => strings.find((p) => p.name === name);
  assert.ok(new RegExp(byName('string.quoted.double.raw.doge').begin).test('bark r"\\d"'));
  assert.ok(!new RegExp(byName('string.quoted.double.raw.doge').begin).test('bark bar"x"'));
  assert.ok(new RegExp(byName('string.quoted.triple.doge').begin).test('such s = """'));
  const close = new RegExp(byName('string.quoted.triple.doge').end);
  assert.ok(close.test('    """.upper()'), 'a closing """ begins its line');
  assert.ok(!close.test('    much """ text'), 'a """ mid-line is text');
  const spec = pattern('format-spec');
  for (const hole of ['{price:,.2f}', '{n:>6}', '{"doge":*^10}', '{n:08_x}', '{r:.1%}']) {
    assert.notEqual(matchAt(spec, hole), -1, `a spec in ${hole}`);
  }
  assert.equal(matchAt(spec, '{xs[1:2]}'), -1, 'a slice colon is not a spec');
});

test('a hole balances nested braces, so a set or dict inside it does not end it', () => {
  const includes = (rule) => rule.patterns.map((p) => p.include);
  const hole = grammar.repository['string-content'].patterns.find(
    (p) => p.name === 'meta.interpolation.doge'
  );
  assert.deepEqual(includes(hole), ['#format-spec', '#hole-code']);
  const code = grammar.repository['hole-code'];
  assert.ok(includes(code).includes('#strings'), 'a hole may hold a string');
  assert.ok(includes(code).includes('#hole-braces'));
  assert.ok(!includes(code).includes('#format-spec'), 'a dict colon is not a spec');
  const braces = grammar.repository['hole-braces'];
  assert.equal(braces.begin, '\\{');
  assert.equal(braces.end, '\\}');
  assert.deepEqual(includes(braces), ['#hole-code']);
});
