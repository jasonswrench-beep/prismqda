import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readSearch, satisfies } from './searchWords';

const hit = (q: string, text: string) => satisfies(readSearch(q), text);

test('plain words are found anywhere, and all of them are needed', () => {
  assert.ok(hit('meet late', 'The Meeting ran LATE'));
  assert.ok(!hit('meet early', 'The meeting ran late'));
  assert.ok(hit('   ', 'anything'));
});

test('a star and a question mark stand for letters of a whole word', () => {
  assert.ok(hit('meeting*', 'Two meetings a day'));
  assert.ok(!hit('meet*', 'a premeeting'));
  assert.ok(hit('wom?n', 'three women'));
  assert.ok(hit('why?', 'but why? he said'), 'a question mark that ends a word is only a question mark');
});

test('a phrase in quotation marks is found as it is written', () => {
  assert.ok(hit('"stand up"', 'our daily stand  up was long'));
  assert.ok(!hit('"stand up"', 'up we stand'));
  assert.ok(hit('"daily sta', 'our daily sta'), 'a mark not closed yet reaches to the end');
  assert.ok(hit('"', 'anything'));
});

test('capital AND, OR, and NOT combine, and small ones are words', () => {
  assert.ok(hit('bus OR train', 'the train'));
  assert.ok(!hit('bus AND train', 'the train'));
  assert.ok(!hit('train NOT late', 'the late train'));
  assert.ok(hit('train NOT late', 'the train'));
  assert.ok(!hit('bus or train', 'the train'));
  assert.ok(hit('OR', 'anything'));
});

test('marks that mean something in a pattern are only marks', () => {
  assert.ok(hit('(a.b)*', 'x (a.b)'));
  assert.ok(!hit('a.b*', 'axb'));
});
