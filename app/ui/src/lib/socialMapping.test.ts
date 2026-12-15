import test from 'node:test';
import assert from 'node:assert/strict';
import { setSocialRole, socialChoicesFromTable, socialMappingFrom, validateSocial } from './socialMapping';
import type { TablePreview } from '../types';

const table = (names: string[]): TablePreview =>
  ({ name: 'T', row_count: 2, columns: names.map((name) => ({ name, label: null, guessed_level: 'text', looks_like: 'text', distinct: 2, empty: 0, mean_words: name === 'what they said' ? 12 : 1, samples: [], suggested_role: 'attribute' })) }) as unknown as TablePreview;

test('the usual names of a comment table are recognized', () => {
  const c = socialChoicesFromTable(table(['post_id', 'thread_id', 'parent_id', 'author', 'created_at', 'score', 'body', 'site']));
  assert.deepEqual(c, { post_id: 'id', thread_id: 'thread', parent_id: 'reply_to', author: 'author', created_at: 'time', score: 'likes', body: 'text', site: 'unused' });
  assert.equal(validateSocial(c), null);
  const m = socialMappingFrom(c);
  assert.deepEqual([m.id_column, m.parent_column, m.container_column, m.text_column], ['post_id', 'parent_id', 'thread_id', 'body']);
});

test('the words are guessed from their length, and replies need an ID', () => {
  let c = socialChoicesFromTable(table(['a', 'what they said']));
  assert.equal(c['what they said'], 'text');
  c = setSocialRole(c, 'a', 'reply_to');
  assert.match(validateSocial(c) ?? '', /ID of each post/);
  c = setSocialRole(c, 'a', 'text');
  assert.deepEqual(c, { a: 'text', 'what they said': 'unused' }, 'one column has each role');
});
