'use strict';

// The editing rules in language-configuration.json: which lines open a block
// (Enter indents after them) and which close one (typing them outdents).

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const config = JSON.parse(
  fs.readFileSync(path.join(__dirname, '..', '..', 'language-configuration.json'), 'utf8')
);
const increase = new RegExp(config.indentationRules.increaseIndentPattern);
const decrease = new RegExp(config.indentationRules.decreaseIndentPattern);
const onEnter = config.onEnterRules.map((rule) => new RegExp(rule.beforeText));
const indentsAfter = (line) => onEnter.some((re) => re.test(line));

test('enter indents after a block opener', () => {
  for (const line of [
    'such greet much name:',
    '    if x > 1:   # big',
    'many Shibe much Animal:',
    'pls',
    'oh no err!',
    'oh no!',
    'anyway',
    'for k, v in {"a": 1}.items():',
  ]) {
    assert.ok(indentsAfter(line), line);
    assert.ok(increase.test(line), line);
  }
});

test('enter keeps the indent after an ordinary line', () => {
  for (const line of ['bark "a:"', 'bark x  # note:', 'such d = {"a": 1}', 'wow']) {
    assert.ok(!indentsAfter(line), line);
    assert.ok(!increase.test(line), line);
  }
});

test('a closing line outdents', () => {
  for (const line of ['    wow', '    else:', '    elif x:', '    oh no err!', '    oh no!', '    anyway']) {
    assert.ok(decrease.test(line), line);
  }
  assert.ok(!decrease.test('    bark wow_count'));
  assert.ok(!decrease.test('    anyway_count = 1'));
});

test('braces pair, comments toggle, and blocks fold by indentation', () => {
  assert.deepEqual(config.brackets, [['[', ']'], ['(', ')'], ['{', '}']]);
  assert.equal(config.comments.lineComment, '#');
  assert.equal(config.folding.offSide, true);
});
