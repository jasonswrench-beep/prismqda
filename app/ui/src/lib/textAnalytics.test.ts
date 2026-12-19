import assert from 'node:assert/strict';
import test from 'node:test';
import type { DictCounts, ReadabilityFigures, ReadabilityReport, WordContexts, WordFrequencies } from '../types';
import { barWidth, contextSummary, dictionaryCountsSummary, easeLabel, entryList, frequencySummary, phraseList, readabilitySummary, shareOf } from './textAnalytics';

const freq = (patch: Partial<WordFrequencies> = {}): WordFrequencies => ({ words: [], total_words: 1234, counted_words: 567, distinct_words: 89, documents: 3, ...patch });
const contexts = (patch: Partial<WordContexts> = {}): WordContexts => ({ items: [], total: 0, documents: 0, ...patch });

test('readability figures are told in one sentence, with what says little and what was left out', () => {
  const figures = (patch: Partial<ReadabilityFigures> = {}): ReadabilityFigures => ({ words: 1200, sentences: 80, syllables: 1700, long_words: 120, words_per_sentence: 15, syllables_per_word: 1.42, long_word_share: 10, reading_ease: 71.3, grade_level: 7.0, few_words: false, ...patch });
  const report = (patch: Partial<ReadabilityReport> = {}): ReadabilityReport => ({ documents: [{ source_id: 1, name: 'A', ...figures() }, { source_id: 2, name: 'B', ...figures({ words: 40, few_words: true }) }], all: figures(), pictures: 0, empty: 0, ...patch });
  assert.equal(readabilitySummary(report()), '2 documents read: 1,200 words in 80 sentences. Together their reading ease is 71.3 (fairly easy) and their grade level 7. 1 document has fewer than 100 words, too few for its figures to say much.');
  assert.match(readabilitySummary(report({ pictures: 2, empty: 1 })), /2 pictures were left out\. 1 document had no words to read\.$/);
  assert.equal(readabilitySummary(report({ documents: [] })), 'There is no document of words to read.');
  assert.deepEqual([95, 85, 75, 65, 55, 40, 10, -20].map(easeLabel), ['very easy', 'easy', 'fairly easy', 'plain', 'fairly hard', 'hard', 'very hard', 'very hard']);
});

test('what was counted is one sentence, and an empty corpus says why', () => {
  assert.equal(frequencySummary(freq()), '567 of 1,234 words were counted, 89 of them different, in 3 documents.');
  assert.equal(frequencySummary(freq({ documents: 1 })), '567 of 1,234 words were counted, 89 of them different, in 1 document.');
  assert.equal(frequencySummary(freq({ documents: 0, total_words: 0 })), 'There is no document of words to read.');
  assert.equal(frequencySummary(freq({ total_words: 0, counted_words: 0, distinct_words: 0 })), 'No words were found in 3 documents.');
});

test('a share is a percentage of the words counted, and a bar is never invisible', () => {
  assert.equal(shareOf(15, 100), '15%');
  assert.equal(shareOf(1, 3), '33.3%');
  assert.equal(shareOf(1, 0), '0%');
  assert.equal(barWidth(50, 100), 50);
  assert.equal(barWidth(1, 1000), 2, 'a rare word still shows a sliver');
  assert.equal(barWidth(5, 0), 0);
});

test('where a word is used is one sentence, and says when the list was cut', () => {
  const item = { source_id: 1, source_name: 'A', start: 0, end: 1, left: '', hit: 'x', right: '' };
  assert.equal(contextSummary(contexts()), 'That word is not used in these documents.');
  assert.equal(contextSummary(contexts({ total: 1, documents: 1, items: [item] })), 'Used 1 time in 1 document.');
  assert.equal(contextSummary(contexts({ total: 1500, documents: 4, items: [item, item] })), 'Used 1,500 times in 4 documents. The first 2 are listed.');
});

test('a list of words keeps the spaces of a phrase, and is split at commas and lines', () => {
  assert.deepEqual(phraseList('cut off, worn  out;fine\nleft behind, fine'), ['cut off', 'worn out', 'fine', 'left behind']);
  assert.deepEqual(phraseList(' , '), []);
  assert.equal(frequencySummary(freq({ documents: 0, total_words: 0 }), true), 'No document here has a passage with that code.');
});

test('the entries of a category are read one to a line or by commas, each once whatever its capitals', () => {
  assert.deepEqual(entryList('fare\n  cost  of living ,FARE\npric*\n\n'), ['fare', 'cost of living', 'pric*']);
  const counts = (matches: number[]): DictCounts => ({
    categories: matches.map((m, i) => ({ id: i, name: `C${i}`, matches: m, passages: m, documents: 1, cases: 0, ruled_out: 0, by_entry: [] })),
    documents: [],
    cases: [],
    passages: 12,
    words: 1,
  });
  assert.equal(dictionaryCountsSummary(counts([3, 0])), '1 of 2 categories matched in 12 passages read (1 word).');
});
