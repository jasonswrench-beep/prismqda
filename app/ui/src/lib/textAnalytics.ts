import type { DictCounts, ReadabilityReport, WordContexts, WordFrequencies } from '../types';
import { num, t, tn } from '../i18n';

/** One sentence that says what was counted: how many words, out of how many, how many different, in how many documents. */
export function frequencySummary(f: WordFrequencies, ofCode = false): string {
  if (f.documents === 0 && ofCode) return t('No document here has a passage with that code.');
  if (f.documents === 0) return t('There is no document of words to read.');
  const documents = tn(f.documents, { one: '{count} document', other: '{count} documents' });
  if (f.total_words === 0) return t('No words were found in {documents}.', { documents });
  return t('{counted} of {total} words were counted, {distinct} of them different, in {documents}.', {
    counted: num(f.counted_words),
    total: num(f.total_words),
    distinct: num(f.distinct_words),
    documents,
  });
}

/** The entries of a dictionary category as typed: one on each line, or separated by commas, each once whatever its capitals. */
export function entryList(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of text.split(/[,;\r\n]+/)) {
    const w = raw.replace(/\s+/g, ' ').trim();
    if (w === '' || seen.has(w.toLowerCase())) continue;
    seen.add(w.toLowerCase());
    out.push(w);
  }
  return out;
}

/** What the dictionary counted, in one sentence. */
export function dictionaryCountsSummary(r: DictCounts): string {
  const matched = r.categories.filter((c) => c.matches > 0).length;
  return t('{matched} of {categories} matched in {passages} read ({words}).', {
    matched: num(matched),
    categories: tn(r.categories.length, { one: '{count} category', other: '{count} categories' }),
    passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }),
    words: tn(r.words, { one: '{count} word', other: '{count} words' }),
  });
}

/** What a Flesch reading ease says in words, by the bands Flesch gave it. */
export function easeLabel(ease: number): string {
  if (ease >= 90) return t('very easy');
  if (ease >= 80) return t('easy');
  if (ease >= 70) return t('fairly easy');
  if (ease >= 60) return t('plain');
  if (ease >= 50) return t('fairly hard');
  if (ease >= 30) return t('hard');
  return t('very hard');
}

/** One sentence that says what readability figures were drawn from, and what was left out. */
export function readabilitySummary(r: ReadabilityReport): string {
  if (r.documents.length === 0) return t('There is no document of words to read.');
  const out = [
    t('{documents} read: {words} in {sentences}. Together their reading ease is {ease} ({label}) and their grade level {grade}.', {
      documents: tn(r.documents.length, { one: '{count} document', other: '{count} documents' }),
      words: tn(r.all.words, { one: '{count} word', other: '{count} words' }),
      sentences: tn(r.all.sentences, { one: '{count} sentence', other: '{count} sentences' }),
      ease: num(r.all.reading_ease, { maximumFractionDigits: 1 }),
      label: easeLabel(r.all.reading_ease),
      grade: num(r.all.grade_level, { maximumFractionDigits: 1 }),
    }),
  ];
  const few = r.documents.filter((d) => d.few_words).length;
  if (few > 0) out.push(tn(few, { one: '{count} document has fewer than 100 words, too few for its figures to say much.', other: '{count} documents have fewer than 100 words, too few for their figures to say much.' }));
  if (r.pictures > 0) out.push(tn(r.pictures, { one: '{count} picture was left out.', other: '{count} pictures were left out.' }));
  if (r.empty > 0) out.push(tn(r.empty, { one: '{count} document had no words to read.', other: '{count} documents had no words to read.' }));
  return out.join(' ');
}

/** What a person typed as a list: words or phrases, separated by commas or semicolons, or one on each line. Spaces belong to a phrase. */
export function phraseList(text: string): string[] {
  return [...new Set(text.split(/[,;\r\n]+/).map((w) => w.replace(/\s+/g, ' ').trim()).filter((w) => w !== ''))];
}

/** A word's share of the words counted, as the language writes a percentage. */
export function shareOf(count: number, counted: number): string {
  return num(counted > 0 ? count / counted : 0, { style: 'percent', maximumFractionDigits: 1 });
}

/** How wide a word's bar is, from 0 to 100, against the commonest word's. */
export function barWidth(count: number, max: number): number {
  return max > 0 ? Math.max(2, Math.round((count / max) * 100)) : 0;
}

/** One sentence that says how often a word is used and in how many documents, and that the list is cut when it is. */
export function contextSummary(c: WordContexts): string {
  if (c.total === 0) return t('That word is not used in these documents.');
  const used = tn(c.total, { one: 'Used {count} time in {documents}.', other: 'Used {count} times in {documents}.' }, { documents: tn(c.documents, { one: '{count} document', other: '{count} documents' }) });
  return c.items.length < c.total ? `${used} ${t('The first {shown} are listed.', { shown: num(c.items.length) })}` : used;
}
