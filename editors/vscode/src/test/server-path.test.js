'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const { serverCommand, resolveCommand, DOCUMENT_SELECTOR } = require('../server-path');

test('the server sees saved and unsaved doge files, never other schemes like git diffs', () => {
  assert.deepEqual(DOCUMENT_SELECTOR, [
    { scheme: 'file', language: 'doge' },
    { scheme: 'untitled', language: 'doge' },
  ]);
});

test('the setting names the command, defaulting to doge', () => {
  assert.equal(serverCommand(undefined), 'doge');
  assert.equal(serverCommand('   '), 'doge');
  assert.equal(serverCommand(' /opt/doge/bin/doge '), '/opt/doge/bin/doge');
});

test('a command resolves through PATH, and a missing one is null', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'doge-path-'));
  const exe = path.join(dir, 'doge');
  fs.writeFileSync(exe, '');
  try {
    assert.equal(resolveCommand('doge', { PATH: dir }, 'linux'), exe);
    assert.equal(resolveCommand(exe, { PATH: '' }, 'linux'), exe);
    assert.equal(resolveCommand('doge', { PATH: os.tmpdir() + '-nowhere' }, 'linux'), null);
    assert.equal(resolveCommand(path.join(dir, 'nope'), {}, 'linux'), null);
  } finally {
    fs.rmSync(dir, { recursive: true });
  }
});

test('Windows tries PATHEXT extensions', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'doge-path-'));
  const exe = path.join(dir, 'doge.EXE');
  fs.writeFileSync(exe, '');
  try {
    assert.equal(resolveCommand('doge', { PATH: dir, PATHEXT: '.EXE' }, 'win32'), exe);
  } finally {
    fs.rmSync(dir, { recursive: true });
  }
});
