import assert from 'node:assert/strict';
import { test } from 'node:test';
import { excerpt } from './excerpt';

test('a passage that fits is whole, on one line', () => {
  assert.equal(excerpt('  in case\n a friend  calls ', 40), 'in case a friend calls');
});
test('a longer passage is cut after a whole word and says so', () => {
  assert.equal(excerpt('in case a friend calls', 13), 'in case a…');
  assert.equal(excerpt('in case a friend calls', 16), 'in case a friend…', 'a word that ends at the limit is kept');
});
test('text without spaces is cut at the limit, between letters', () => {
  assert.equal(excerpt('👩a👩b👩c', 3), '👩a👩…');
});
