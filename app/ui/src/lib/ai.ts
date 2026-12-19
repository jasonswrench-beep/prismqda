// AI through prompt packets: turning the form into a request, and saying in words what a packet holds, what was left out of it,
// and what became of an answer. Plain functions, so they can be tested without a screen.

import type { AiAnswerOutcome, AiCodeSummary, CodebookCheckArgs, CodebookGap, CodebookOutcome, CodebookPacket, CodebookProblem, AiPacket, AiRunRow, ComparedPair, ComparedRow, ComparedVoice, Judgment, PacketArgs, ReviewArgs, ReviewItem, ReviewOutcome, ReviewPacket, SummaryAnswer, SummaryArgs, CompareBy, SplitOutcome, SplitPacket, SummaryOutcome, SummaryPacket, ProposeArgs, ProposeOutcome, ProposePacket } from '../types';
import { num, t, tn } from '../i18n';

export const DEFAULT_LIMIT = 40;
export const MAX_LIMIT = 200;
/** A whole document goes in parts of about this many characters, and the person may choose from the least to the most. */
export const DEFAULT_PART_CHARS = 60000;
export const MIN_PART_CHARS = 5000;
export const MAX_PART_CHARS = 300000;
/** The most answers one packet takes. */
export const MAX_ANSWERS = 5;

/** Which documents a packet is made from. */
export interface AiScope {
  scope: 'all' | 'documents' | 'case';
  sourceIds: number[];
  caseId: number | null;
}

/** Everything on the packet form. It is kept while the person moves between pages. */
export interface AiSetup extends AiScope {
  /** The codes to ask about; none chosen means every code that may be sent. */
  codeIds: number[];
  onlyUncoded: boolean;
  /** How many passages, as typed. */
  limit: string;
  /** How many passages to pass over first (set when going on from an earlier packet). */
  skip: number;
  /** Send one whole document in order, rather than passages one by one. */
  whole: boolean;
  documentId: number | null;
  /** About how many characters a part holds, as typed. */
  partSize: string;
}

export function emptyAiSetup(): AiSetup {
  return { scope: 'all', sourceIds: [], caseId: null, codeIds: [], onlyUncoded: true, limit: String(DEFAULT_LIMIT), skip: 0, whole: false, documentId: null, partSize: String(DEFAULT_PART_CHARS) };
}

const count = (n: number, one: string, many = `${one}s`): string => `${num(n)} ${n === 1 ? one : many}`;

/** The request the form stands for, or the one thing still missing, in words. */
export function packetArgs(s: AiSetup): { args: PacketArgs } | { problem: string } {
  if (s.whole) {
    if (s.documentId === null) return { problem: t('Choose the document to send.') };
    const typedSize = s.partSize.replace(/[\s,.]/g, '');
    const size = typedSize === '' ? DEFAULT_PART_CHARS : Number(typedSize);
    if (!Number.isInteger(size) || size < MIN_PART_CHARS || size > MAX_PART_CHARS) return { problem: t('Say how many characters a part may hold, a whole number from {min} to {max}.', { min: num(MIN_PART_CHARS), max: num(MAX_PART_CHARS) }) };
    const whole: PacketArgs = { document_id: s.documentId, part_characters: size };
    if (s.codeIds.length > 0) whole.code_ids = s.codeIds;
    if (s.skip > 0) whole.skip = s.skip;
    return { args: whole };
  }
  const args: PacketArgs = { only_uncoded: s.onlyUncoded };
  const missing = addScope(args, s);
  if (missing) return { problem: missing };
  const typed = s.limit.trim();
  const n = typed === '' ? DEFAULT_LIMIT : Number(typed);
  if (!Number.isInteger(n) || n < 1 || n > MAX_LIMIT) return { problem: t('Say how many passages to send, a whole number from 1 to {MAX_LIMIT}.', { MAX_LIMIT }) };
  args.limit = n;
  if (s.codeIds.length > 0) args.code_ids = s.codeIds;
  if (s.skip > 0) args.skip = s.skip;
  return { args };
}

/** Puts the chosen documents in a request, or says what is still missing. */
function addScope(args: PacketArgs | ReviewArgs | SummaryArgs | ProposeArgs, s: AiScope): string | null {
  if (s.scope === 'documents') {
    if (s.sourceIds.length === 0) return t('Choose at least one document, or use every document.');
    args.source_ids = s.sourceIds;
  }
  if (s.scope === 'case') {
    if (s.caseId === null) return t('Choose a case, or use every document.');
    args.case_id = s.caseId;
  }
  return null;
}

/** What a packet holds and what was kept out of it, one fact to a sentence. */
export function packetSentences(p: AiPacket): string[] {
  const out: string[] = [];
  const d = p.document;
  if (d) {
    out.push(
      d.parts === 1
        ? t('The packet holds the whole of {name}, in order: {count}.', { name: d.name, count: tn(p.passages, { one: '{count} passage', other: '{count} passages' }) })
        : t('The packet holds part {part} of {parts} of {name}, in order: {count}.', { part: num(d.part), parts: num(d.parts), name: d.name, count: tn(p.passages, { one: '{count} passage', other: '{count} passages' }) }),
    );
  }
  // A packet reopened from the log has its text but not the names of its codes.
  out.push(
    p.codes.length === 0
      ? t('The packet has {count}, {count2} in all.', { count: tn(p.passages, { one: '{count} passage', other: '{count} passages' }), count2: tn(p.characters, { one: '{count} character', other: '{count} characters' }) })
      : t('The packet has {count} and {count2} ({list}), {count3} in all.', { count: tn(p.passages, { one: '{count} passage', other: '{count} passages' }), count2: tn(p.codes.length, { one: '{count} code', other: '{count} codes' }), list: p.codes.map((c) => c.name).join(', '), count3: tn(p.characters, { one: '{count} character', other: '{count} characters' }) }),
  );
  const l = p.left_out;
  if (l.documents_not_shared > 0) out.push(tn(l.documents_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.documents_not_shared, { one: '{count} document', other: '{count} documents' }) }));
  if (l.passages_not_shared > 0) out.push(tn(l.passages_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.passages_not_shared, { one: '{count} passage', other: '{count} passages' }) }));
  if (l.already_coded > 0) out.push(tn(l.already_coded, { one: '{count} you have already coded was left out.', other: '{count} you have already coded were left out.' }, { count: tn(l.already_coded, { one: '{count} passage', other: '{count} passages' }) }));
  if (l.too_long > 0) out.push(tn(l.too_long, { one: '{count} too long to quote exactly was left out.', other: '{count} too long to quote exactly were left out.' }, { count: tn(l.too_long, { one: '{count} passage', other: '{count} passages' }) }));
  if (l.pictures > 0) out.push(tn(l.pictures, { one: '{count} was left out, because a packet carries words only.', other: '{count} were left out, because a packet carries words only.' }, { count: tn(l.pictures, { one: '{count} picture', other: '{count} pictures' }) }));
  if (l.codes.length > 0) out.push(tn(l.codes.length, { one: '{count} may not be sent and was left out: {list}.', other: '{count} may not be sent and were left out: {list}.' }, { count: tn(l.codes.length, { one: '{count} code', other: '{count} codes' }), list: l.codes.join(', ') }));
  if (p.more_after > 0 && !d) out.push(t('{count} could go in another packet.', { count: tn(p.more_after, { one: '{count} more passage', other: '{count} more passages' }) }));
  if (d && d.part < d.parts) out.push(t('The rest of the document goes in the next parts, each a packet of its own.'));
  return out;
}

/** What became of a pasted answer. */
export function outcomeSentences(o: AiAnswerOutcome): string[] {
  const out: string[] = [];
  out.push(o.read === 0 ? t('The answer held no suggestions.') : t('The answer held {count}.', { count: tn(o.read, { one: '{count} suggestion', other: '{count} suggestions' }) }));
  if (o.suggested > 0) out.push(tn(o.suggested, { one: '{count} passed the check and is waiting in the review queue. Nothing is coded until you accept it.', other: '{count} passed the check and are waiting in the review queue. Nothing is coded until you accept it.' }, { count: tn(o.suggested, { one: '{count} suggestion', other: '{count} suggestions' }) }));
  else if (o.read > 0) out.push(t('None passed the check, so nothing was sent to the review queue.'));
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} was refused by the check.', other: '{count} were refused by the check.' }, { count: tn(o.rejected.length, { one: '{count} suggestion', other: '{count} suggestions' }) }));
  if (o.already_coded > 0) out.push(tn(o.already_coded, { one: '{count} repeated coding you already did and was left out.', other: '{count} repeated coding you already did and were left out.' }, { count: tn(o.already_coded, { one: '{count} suggestion', other: '{count} suggestions' }) }));
  if (o.already_waiting > 0) out.push(tn(o.already_waiting, { one: '{count} was already waiting in the review queue and was left out.', other: '{count} were already waiting in the review queue and were left out.' }, { count: tn(o.already_waiting, { one: '{count} suggestion', other: '{count} suggestions' }) }));
  out.push(...answerSentences(o));
  return out;
}

/** What to know about an answer beside the others to the same packet. */
function answerSentences(o: { answers: number; same_as: string | null }): string[] {
  const out: string[] = [];
  if (o.answers > 1) out.push(t('This packet now has {answers} answers.', { answers: num(o.answers) }));
  if (o.same_as !== null) out.push(t('This answer is word for word the same as the one from {model}. Check that you did not paste the same text twice.', { model: o.same_as }));
  return out;
}

/** One line for a run in the log. */
export function runLine(r: AiRunRow): string {
  if (r.task === 'check_codebook') {
    if (!r.answered) return t('{codes} sent for a check of the codebook; no answer pasted yet', { codes: tn(r.passages, { one: '{count} code', other: '{count} codes' }) });
    const said = t('{findings} about {codes}', { findings: tn(r.suggested, { one: '{count} finding', other: '{count} findings' }), codes: tn(r.passages, { one: '{count} code', other: '{count} codes' }) });
    return r.checker_rejected > 0 ? `${said}, ${t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) })}` : said;
  }
  if (r.task === 'propose_codes') {
    if (!r.answered) return t('{passages} sent for codes for the codebook; no answer pasted yet', { passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }) });
    const said = t('{codes} proposed from {passages}', { codes: tn(r.suggested, { one: '{count} code', other: '{count} codes' }), passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }) });
    return r.checker_rejected > 0 ? `${said}, ${t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) })}` : said;
  }
  if (r.task === 'split_code') {
    if (!r.answered) return t('{passages} of one code sent to be split; no answer pasted yet', { passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }) });
    const said = t('{groups} proposed from {passages}', { groups: tn(r.suggested, { one: '{count} narrower code', other: '{count} narrower codes' }), passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }) });
    return r.checker_rejected > 0 ? `${said}, ${t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) })}` : said;
  }
  if (r.task === 'summarize_code') {
    if (!r.answered) return t('{passages} of one code sent for a summary; no answer pasted yet', { passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }) });
    const said = t('A summary of {passages} in {points}', { passages: tn(r.passages, { one: '{count} passage', other: '{count} passages' }), points: tn(r.suggested, { one: '{count} point', other: '{count} points' }) });
    return r.checker_rejected > 0 ? `${said}, ${t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) })}` : said;
  }
  if (r.task === 'review_codings') {
    if (!r.answered) return t('{codings} sent for a second look; no answer pasted yet', { codings: tn(r.passages, { one: '{count} coding', other: '{count} codings' }) });
    const said = t('{judged} of {codings} judged', { judged: num(r.suggested), codings: tn(r.passages, { one: '{count} coding', other: '{count} codings' }) });
    return r.checker_rejected > 0 ? `${said}, ${t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) })}` : said;
  }
  if (!r.answered) return t('{count} and {count2} sent; no answer pasted yet', { count: tn(r.passages, { one: '{count} passage', other: '{count} passages' }), count2: tn(r.codes, { one: '{count} code', other: '{count} codes' }) });
  const parts = [t('{suggestions} sent to the review queue', { suggestions: tn(r.suggested, { one: '{count} suggestion', other: '{count} suggestions' }) })];
  if (r.checker_rejected > 0) parts.push(t('{checker_rejected} refused by the check', { checker_rejected: num(r.checker_rejected) }));
  parts.push(t('{accepted} accepted', { accepted: num(r.accepted) }), t('{rejected} rejected', { rejected: num(r.rejected) }), t('{pending} waiting', { pending: num(r.pending) }));
  return parts.join(', ');
}

/** One refused suggestion, told by its number and, when it has them, the passage and code it named. */
export function suggestionLine(r: { number: number; passage?: string | number | null; code?: string | number | null; why: string }): string {
  if (r.passage && r.code) return t('Suggestion {number}, passage {passage}, code {code}: {why}.', { number: r.number, passage: r.passage, code: r.code, why: r.why });
  if (r.passage) return t('Suggestion {number}, passage {passage}: {why}.', { number: r.number, passage: r.passage, why: r.why });
  if (r.code) return t('Suggestion {number}, code {code}: {why}.', { number: r.number, code: r.code, why: r.why });
  return t('Suggestion {number}: {why}.', { number: r.number, why: r.why });
}

/** A short name for a run: the model, or what it still lacks. */
export function runName(r: Pick<AiRunRow, 'id' | 'model' | 'answered' | 'answer_of'>): string {
  const id = r.answer_of ?? r.id;
  return r.answered ? t('Packet {id}, answered by {model}', { id, model: r.model }) : t('Packet {id}, not answered yet', { id });
}

// ---------------------------------------------------------------- several answers to one packet (decision 209)

/** Whether a run asked for suggested codings, whose answers can be compared. */
export function isPacketWithCodings(r: AiRunRow): boolean {
  return r.task === undefined || r.task === 'code_with_codebook';
}

/** The packet to compare: the one chosen while it is there, else the newest with several answers, else the newest with one. Runs come newest first. */
export function pickComparison(runs: readonly AiRunRow[], chosen: number | null): number | null {
  const packets = runs.filter((r) => isPacketWithCodings(r) && r.answered && r.answer_of == null);
  if (chosen !== null && packets.some((r) => r.id === chosen)) return chosen;
  return (packets.find((p) => runs.some((r) => r.answer_of === p.id)) ?? packets[0])?.id ?? null;
}

export type CompareFilter = 'pending' | 'all' | 'every' | 'some';

export function compareFilter(row: ComparedRow, filter: CompareFilter, answers: number): boolean {
  if (filter === 'all') return true;
  if (filter === 'pending') return row.status === 'pending';
  const said = new Set(row.voices.map((v) => v.run_id)).size;
  return filter === 'every' ? said === answers : said < answers;
}

/** The different words in which a coding was suggested, each with everyone who used them and the run to accept them from (null when there is nothing to accept). */
export interface Wording {
  key: string;
  quote: string;
  voices: ComparedVoice[];
  accept: number | null;
}

export function wordings(row: ComparedRow): Wording[] {
  const out: Wording[] = [];
  for (const v of row.voices) {
    // Once a row is being decided only what still waits can be chosen; answers that share a suggestion share its words.
    const key = v.proposal_id !== null ? `p${v.proposal_id}` : `q${v.quote}`;
    const same = out.find((w) => w.key === key);
    if (same) same.voices.push(v);
    else out.push({ key, quote: v.quote, voices: [v], accept: v.waiting ? v.run_id : null });
  }
  return out;
}

/** A passage divided at the words quoted from it. The whole passage is meant when nothing was quoted, and when the words are not found as they are. */
export function splitAt(text: string, quote: string): { before: string; words: string; after: string } {
  const q = quote.replace(/\s+/g, ' ').trim();
  const at = q === '' ? -1 : text.indexOf(q);
  if (at < 0) return { before: '', words: q !== '' && text === '' ? q : text, after: '' };
  return { before: text.slice(0, at), words: q, after: text.slice(at + q.length) };
}

/** What two models both suggested, as a share of what either did. */
export function shareOf(p: ComparedPair): string {
  const either = p.both + p.only_a + p.only_b;
  return either === 0 ? t('nothing to compare') : t('{percent}% of {either}', { percent: num(Math.round((100 * p.both) / either)), either: num(either) });
}

export function rowStatus(status: ComparedRow['status']): string {
  if (status === 'accepted') return t('Accepted');
  if (status === 'rejected') return t('Rejected');
  if (status === 'coded') return t('You had already coded this');
  if (status === 'withdrawn') return t('No longer in the review queue');
  return t('Waiting');
}

// ---------------------------------------------------------------- a second look at codings (decision 210)

export interface ReviewSetup extends AiScope {
  codeIds: number[];
  limit: string;
  skip: number;
}

export function emptyReviewSetup(): ReviewSetup {
  return { scope: 'all', sourceIds: [], caseId: null, codeIds: [], limit: String(DEFAULT_LIMIT), skip: 0 };
}

export function reviewArgs(s: ReviewSetup): { args: ReviewArgs } | { problem: string } {
  const args: ReviewArgs = {};
  const missing = addScope(args, s);
  if (missing) return { problem: missing };
  const typed = s.limit.trim();
  const n = typed === '' ? DEFAULT_LIMIT : Number(typed);
  if (!Number.isInteger(n) || n < 1 || n > MAX_LIMIT) return { problem: t('Say how many codings to send, a whole number from 1 to {MAX_LIMIT}.', { MAX_LIMIT }) };
  args.limit = n;
  if (s.codeIds.length > 0) args.code_ids = s.codeIds;
  if (s.skip > 0) args.skip = s.skip;
  return { args };
}

const codingsOf = (n: number): string => tn(n, { one: '{count} coding', other: '{count} codings' });

/** What a review packet holds and what was kept out of it. */
export function reviewSentences(p: ReviewPacket): string[] {
  const characters = tn(p.characters, { one: '{count} character', other: '{count} characters' });
  const out = [
    p.codes.length === 0
      ? t('The packet has {count}, {count2} in all.', { count: codingsOf(p.codings), count2: characters })
      : t('The packet has {count} with {count2} ({list}), {count3} in all.', { count: codingsOf(p.codings), count2: tn(p.codes.length, { one: '{count} code', other: '{count} codes' }), list: p.codes.map((c) => c.name).join(', '), count3: characters }),
  ];
  const l = p.left_out;
  if (l.documents_not_shared > 0) out.push(tn(l.documents_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.documents_not_shared, { one: '{count} document', other: '{count} documents' }) }));
  if (l.codings_not_shared > 0) out.push(tn(l.codings_not_shared, { one: '{count} on words marked do not share was left out.', other: '{count} on words marked do not share were left out.' }, { count: codingsOf(l.codings_not_shared) }));
  if (l.too_long > 0) out.push(tn(l.too_long, { one: '{count} of a very long passage was left out.', other: '{count} of very long passages were left out.' }, { count: codingsOf(l.too_long) }));
  if (l.pictures > 0) out.push(tn(l.pictures, { one: '{count} was left out, because a packet carries words only.', other: '{count} were left out, because a packet carries words only.' }, { count: tn(l.pictures, { one: '{count} picture', other: '{count} pictures' }) }));
  if (l.codes.length > 0) out.push(tn(l.codes.length, { one: '{count} may not be sent and was left out: {list}.', other: '{count} may not be sent and were left out: {list}.' }, { count: tn(l.codes.length, { one: '{count} code', other: '{count} codes' }), list: l.codes.join(', ') }));
  if (p.more_after > 0) out.push(t('{count} could go in another packet.', { count: tn(p.more_after, { one: '{count} more coding', other: '{count} more codings' }) }));
  return out;
}

/** What became of an answer that judged codings. */
export function reviewOutcomeSentences(o: ReviewOutcome): string[] {
  const out = [t('The model called {matches} a match, {mismatches} a mismatch, and {questionable} questionable. No coding was changed.', { matches: num(o.matches), mismatches: num(o.mismatches), questionable: num(o.questionable) })];
  if (o.not_judged > 0) out.push(tn(o.not_judged, { one: '{count} was not judged.', other: '{count} were not judged.' }, { count: codingsOf(o.not_judged) }));
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} was refused by the check.', other: '{count} were refused by the check.' }, { count: tn(o.rejected.length, { one: '{count} judgment', other: '{count} judgments' }) }));
  out.push(...answerSentences(o));
  return out;
}

export function judgmentName(j: Judgment): string {
  return j === 'match' ? t('Match') : j === 'mismatch' ? t('Mismatch') : t('Questionable');
}

/** The order in which codings are looked at: called a mismatch by any model first, then questionable, then not judged, then a match. */
export function judgmentRank(i: ReviewItem): number {
  if (i.voices.some((v) => v.judgment === 'mismatch')) return 0;
  if (i.voices.some((v) => v.judgment === 'questionable')) return 1;
  return i.voices.length === 0 ? 2 : 3;
}

export type ReviewFilter = 'doubtful' | 'done' | 'all';

export function reviewFilter(i: ReviewItem, filter: ReviewFilter): boolean {
  if (filter === 'all') return true;
  return filter === 'done' ? i.state !== 'open' : i.state === 'open' && judgmentRank(i) < 2;
}

export function itemState(i: ReviewItem): string {
  if (i.state === 'kept') return t('You kept it');
  if (i.state === 'changed') return t('Now coded {code}', { code: i.now_code ?? '' });
  if (i.state === 'removed') return t('Removed');
  return t('Waiting');
}

// ---------------------------------------------------------------- a summary of one code's passages (decision 213)

export interface SummarySetup extends AiScope {
  /** What the passages are: those of a code, or those a search finds (decision 218). */
  basis: 'code' | 'search';
  codeId: number | null;
  search: string;
  /** The variable whose groups are compared, as `case:Age`; empty for no comparison. */
  compareBy: string;
  /** Only the codings of the person using the project; every coder's otherwise. */
  onlyMine: boolean;
  limit: string;
  skip: number;
}

/** The most groups a compared summary takes; the engine refuses more. */
export const MAX_SUMMARY_GROUPS = 6;

export function emptySummarySetup(): SummarySetup {
  return { scope: 'all', sourceIds: [], caseId: null, basis: 'code', codeId: null, search: '', compareBy: '', onlyMine: false, limit: String(DEFAULT_LIMIT), skip: 0 };
}

/** The request the summary form stands for, or the one thing still missing. `me` is the coder using the project. */
export function summaryArgs(s: SummarySetup, me: number | null): { args: SummaryArgs } | { problem: string } {
  let args: SummaryArgs;
  if (s.basis === 'search') {
    if (s.search.trim() === '') return { problem: t('Type the words to search for.') };
    args = { search: s.search.trim() };
  } else {
    if (s.codeId === null) return { problem: t('Choose the code whose passages are to be summarized.') };
    args = { code_id: s.codeId };
  }
  const split = s.compareBy.indexOf(':');
  if (split > 0) args.compare_by = { applies_to: s.compareBy.slice(0, split) as CompareBy['applies_to'], name: s.compareBy.slice(split + 1) };
  const missing = addScope(args, s);
  if (missing) return { problem: missing };
  const typed = s.limit.trim();
  const n = typed === '' ? DEFAULT_LIMIT : Number(typed);
  if (!Number.isInteger(n) || n < 1 || n > MAX_LIMIT) return { problem: t('Say how many passages to send, a whole number from 1 to {MAX_LIMIT}.', { MAX_LIMIT }) };
  args.limit = n;
  if (s.basis === 'code' && s.onlyMine && me !== null) args.coder_id = me;
  if (s.skip > 0) args.skip = s.skip;
  return { args };
}

const passagesOf = (n: number): string => tn(n, { one: '{count} passage', other: '{count} passages' });

/** What a summary packet holds and what was kept out of it. */
export function summarySentences(p: SummaryPacket): string[] {
  const characters = tn(p.characters, { one: '{count} character', other: '{count} characters' });
  const out = [p.search !== null
    ? t('The packet has {count} found by the search {search}, {count2} in all.', { count: passagesOf(p.passages), search: `“${p.search}”`, count2: characters })
    : t('The packet has {count} coded {code}, {count2} in all.', { count: passagesOf(p.passages), code: p.code_name, count2: characters })];
  if (p.compare_by !== null && p.groups.length > 0) {
    out.push(t('They are compared across {count} by {name}: {groups}.', { count: tn(p.groups.length, { one: '{count} group', other: '{count} groups' }), name: p.compare_by.name, groups: p.groups.map((g) => t('{label}, {value} ({passages})', { label: g.label, value: g.value, passages: passagesOf(g.passages) })).join('; ') }));
  }
  const l = p.left_out;
  if ((l.no_group ?? 0) > 0) out.push(tn(l.no_group ?? 0, { one: '{count} where {name} has no value was left out.', other: '{count} where {name} has no value were left out.' }, { count: passagesOf(l.no_group ?? 0), name: p.compare_by?.name ?? '' }));
  if ((l.two_groups ?? 0) > 0) out.push(tn(l.two_groups ?? 0, { one: '{count} that falls in two groups was left out.', other: '{count} that fall in two groups were left out.' }, { count: passagesOf(l.two_groups ?? 0) }));
  if (l.documents_not_shared > 0) out.push(tn(l.documents_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.documents_not_shared, { one: '{count} document', other: '{count} documents' }) }));
  if (l.passages_not_shared > 0) out.push(tn(l.passages_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: passagesOf(l.passages_not_shared) }));
  if (l.too_long > 0) out.push(tn(l.too_long, { one: '{count} too long to quote exactly was left out.', other: '{count} too long to quote exactly were left out.' }, { count: passagesOf(l.too_long) }));
  if (l.pictures > 0) out.push(tn(l.pictures, { one: '{count} was left out, because a packet carries words only.', other: '{count} were left out, because a packet carries words only.' }, { count: tn(l.pictures, { one: '{count} picture', other: '{count} pictures' }) }));
  if (p.more_after > 0) out.push(t('{count} could go in another packet.', { count: tn(p.more_after, { one: '{count} more passage', other: '{count} more passages' }) }));
  return out;
}

/** What became of a pasted summary. */
export function summaryOutcomeSentences(o: SummaryOutcome): string[] {
  const out: string[] = [];
  if (o.points > 0) {
    out.push(t('{points} kept, with {quotes} found word for word in the passages. Nothing in the project was changed.', { points: tn(o.points, { one: '{count} point was', other: '{count} points were' }), quotes: tn(o.quotes, { one: '{count} quotation', other: '{count} quotations' }) }));
  } else {
    out.push(o.read === 0 ? t('The answer held no points.') : t('No point was kept: none had a quotation that was found word for word in the passages.'));
  }
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} thing was refused by the check.', other: '{count} things were refused by the check.' }));
  out.push(...answerSentences(o));
  return out;
}

/** What a split packet holds and what was kept out of it. */
export function splitSentences(p: SplitPacket): string[] {
  const out = [t('The packet has {count} coded {code}, {count2} in all.', { count: passagesOf(p.passages), code: p.code_name, count2: tn(p.characters, { one: '{count} character', other: '{count} characters' }) })];
  const l = p.left_out;
  if (l.documents_not_shared > 0) out.push(tn(l.documents_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.documents_not_shared, { one: '{count} document', other: '{count} documents' }) }));
  if (l.passages_not_shared > 0) out.push(tn(l.passages_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: passagesOf(l.passages_not_shared) }));
  if (l.too_long > 0) out.push(tn(l.too_long, { one: '{count} too long to quote exactly was left out.', other: '{count} too long to quote exactly were left out.' }, { count: passagesOf(l.too_long) }));
  if (l.pictures > 0) out.push(tn(l.pictures, { one: '{count} was left out, because a packet carries words only.', other: '{count} were left out, because a packet carries words only.' }, { count: tn(l.pictures, { one: '{count} picture', other: '{count} pictures' }) }));
  if (p.more > 0) out.push(t('{count} did not fit; the first ones in the order of your documents were sent.', { count: tn(p.more, { one: '{count} more passage', other: '{count} more passages' }) }));
  return out;
}

/** What came of a pasted split. */
export function splitOutcomeSentences(o: SplitOutcome): string[] {
  const out: string[] = [];
  if (o.groups > 0) out.push(t('{groups} kept. Nothing in the codebook was changed: each is made only when you choose it below.', { groups: tn(o.groups, { one: '{count} narrower code was', other: '{count} narrower codes were' }) }));
  else out.push(o.read === 0 ? t('The answer held no narrower codes.') : t('No narrower code was kept: none had a name of its own and passages of the packet.'));
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} thing was refused by the check.', other: '{count} things were refused by the check.' }));
  out.push(...answerSentences(o));
  return out;
}

// ---------------------------------------------------------------- codes proposed from passages (decision 219)

export interface ProposeSetup extends AiScope {
  onlyUncoded: boolean;
  /** Tell the model the names of the codes there are already. */
  tellCodes: boolean;
  limit: string;
  skip: number;
}

export function emptyProposeSetup(): ProposeSetup {
  return { scope: 'all', sourceIds: [], caseId: null, onlyUncoded: true, tellCodes: true, limit: String(DEFAULT_LIMIT), skip: 0 };
}

export function proposeArgs(s: ProposeSetup): { args: ProposeArgs } | { problem: string } {
  const args: ProposeArgs = { only_uncoded: s.onlyUncoded, tell_codes: s.tellCodes };
  const missing = addScope(args, s);
  if (missing) return { problem: missing };
  const typed = s.limit.trim();
  const n = typed === '' ? DEFAULT_LIMIT : Number(typed);
  if (!Number.isInteger(n) || n < 1 || n > MAX_LIMIT) return { problem: t('Say how many passages to send, a whole number from 1 to {MAX_LIMIT}.', { MAX_LIMIT }) };
  args.limit = n;
  if (s.skip > 0) args.skip = s.skip;
  return { args };
}

/** What a packet that asks for codes holds and what was kept out of it. */
export function proposeSentences(p: ProposePacket): string[] {
  const out = [p.told_codes > 0
    ? t('The packet has {count} and the names of {codes} you have already, {count2} in all.', { count: passagesOf(p.passages), codes: tn(p.told_codes, { one: '{count} code', other: '{count} codes' }), count2: tn(p.characters, { one: '{count} character', other: '{count} characters' }) })
    : t('The packet has {count}, {count2} in all, and nothing of your codebook.', { count: passagesOf(p.passages), count2: tn(p.characters, { one: '{count} character', other: '{count} characters' }) })];
  const l = p.left_out;
  if (l.documents_not_shared > 0) out.push(tn(l.documents_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: tn(l.documents_not_shared, { one: '{count} document', other: '{count} documents' }) }));
  if (l.passages_not_shared > 0) out.push(tn(l.passages_not_shared, { one: '{count} marked do not share was left out.', other: '{count} marked do not share were left out.' }, { count: passagesOf(l.passages_not_shared) }));
  if (l.already_coded > 0) out.push(tn(l.already_coded, { one: '{count} you have already coded was left out.', other: '{count} you have already coded were left out.' }, { count: passagesOf(l.already_coded) }));
  if (l.too_long > 0) out.push(tn(l.too_long, { one: '{count} too long to quote exactly was left out.', other: '{count} too long to quote exactly were left out.' }, { count: passagesOf(l.too_long) }));
  if (l.pictures > 0) out.push(tn(l.pictures, { one: '{count} was left out, because a packet carries words only.', other: '{count} were left out, because a packet carries words only.' }, { count: tn(l.pictures, { one: '{count} picture', other: '{count} pictures' }) }));
  if (p.more_after > 0) out.push(t('{count} could go in another packet.', { count: tn(p.more_after, { one: '{count} more passage', other: '{count} more passages' }) }));
  return out;
}

/** What came of the codes pasted back. */
export function proposeOutcomeSentences(o: ProposeOutcome): string[] {
  const out: string[] = [];
  if (o.codes > 0) out.push(t('{codes} kept, with {quotes} found word for word in the passages. Nothing in the codebook was changed: a code is made only when you choose it below.', { codes: tn(o.codes, { one: '{count} code was', other: '{count} codes were' }), quotes: tn(o.quotes, { one: '{count} quotation', other: '{count} quotations' }) }));
  else out.push(o.read === 0 ? t('The answer held no codes.') : t('No code was kept: none had a quotation that was found word for word in the passages.'));
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} thing was refused by the check.', other: '{count} things were refused by the check.' }));
  out.push(...answerSentences(o));
  return out;
}

/** One thing the check of proposed codes refused, told by the code it came with. */
export function refusedProposeLine(r: { number: number; passage?: string | null; code?: string | null; why: string }): string {
  if (r.code && r.passage) return t('Code {number} ({code}), passage {passage}: {why}.', { number: r.number, code: r.code, passage: r.passage, why: r.why });
  if (r.code) return t('Code {number} ({code}): {why}.', { number: r.number, code: r.code, why: r.why });
  return t('Code {number}: {why}.', { number: r.number, why: r.why });
}

/** One thing the check of a split refused, told by the narrower code it came with. */
export function refusedSplitLine(r: { number: number; passage?: string | null; code?: string | null; why: string }): string {
  if (r.code && r.passage) return t('Narrower code {number} ({code}), passage {passage}: {why}.', { number: r.number, code: r.code, passage: r.passage, why: r.why });
  if (r.code) return t('Narrower code {number} ({code}): {why}.', { number: r.number, code: r.code, why: r.why });
  return t('Narrower code {number}: {why}.', { number: r.number, why: r.why });
}

/** One refused point or quotation. */
export function refusedLine(r: { number: number; passage?: string | number | null; why: string }): string {
  return r.passage ? t('Point {number}, passage {passage}: {why}.', { number: r.number, passage: r.passage, why: r.why }) : t('Point {number}: {why}.', { number: r.number, why: r.why });
}

/** A summary as plain text, to paste into a memo or a draft. Each quotation names its document; the first line says who wrote it. */
export function summaryText(s: Pick<AiCodeSummary, 'code_name' | 'passages'> & Partial<Pick<AiCodeSummary, 'search' | 'compare_by' | 'groups'>>, a: SummaryAnswer): string {
  const checked = t('Every quotation was checked word for word against the documents; the points are the model’s reading, not checked.');
  const lines = [
    s.search
      ? `${t('Summary of {count} found by the search {search}, written by {model}.', { count: passagesOf(s.passages), search: `“${s.search}”`, model: a.model })} ${checked}`
      : `${t('Summary of {count} coded {code}, written by {model}.', { count: passagesOf(s.passages), code: s.code_name, model: a.model })} ${checked}`,
  ];
  const groups = s.groups ?? [];
  if (s.compare_by && groups.length > 0) lines.push(t('Groups by {name}: {groups}.', { name: s.compare_by.name, groups: groups.map((g) => `${g.label} = ${g.value}`).join(', ') }));
  lines.push('');
  for (const p of a.points) {
    lines.push(p.groups?.length ? `- [${p.groups.join(', ')}] ${p.point}` : `- ${p.point}`);
    for (const q of p.quotes) lines.push(q.group ? `    “${q.text}” (${q.source_name}; ${q.group})` : `    “${q.text}” (${q.source_name})`);
  }
  return lines.join('\n');
}

// ---------------------------------------------------------------- a check of the codebook (decision 214)

export interface CodebookSetup {
  /** The code whose branch is checked; the whole codebook when none. */
  branch: number | null;
  /** Up to three short coded passages go with each code. */
  examples: boolean;
}

export function emptyCodebookSetup(): CodebookSetup {
  return { branch: null, examples: false };
}

export function codebookArgs(s: CodebookSetup): CodebookCheckArgs {
  const args: CodebookCheckArgs = {};
  if (s.branch !== null) args.parent_id = s.branch;
  if (s.examples) args.examples = true;
  return args;
}

/** What a codebook packet holds and what was kept out of it. */
export function codebookSentences(p: CodebookPacket): string[] {
  const out = [t('The packet has {codes}, {characters} in all.', { codes: tn(p.codes, { one: '{count} code', other: '{count} codes' }), characters: tn(p.characters, { one: '{count} character', other: '{count} characters' }) })];
  out.push(p.examples > 0
    ? t('It holds {count} as examples of how the codes were used.', { count: tn(p.examples, { one: '{count} coded passage', other: '{count} coded passages' }) })
    : t('It holds no passage of any document.'));
  if (p.left_out.length > 0) out.push(tn(p.left_out.length, { one: '{count} code marked do not share or not for AI was left out: {names}.', other: '{count} codes marked do not share or not for AI were left out: {names}.' }, { names: p.left_out.join(', ') }));
  return out;
}

/** What became of a pasted check. */
export function codebookOutcomeSentences(o: CodebookOutcome): string[] {
  const out: string[] = [];
  if (o.findings > 0) out.push(t('{findings} kept. Nothing in the codebook was changed; each finding waits for you to read it.', { findings: tn(o.findings, { one: '{count} finding was', other: '{count} findings were' }) }));
  else out.push(o.read === 0 ? t('The model found nothing to say about the codebook.') : t('No finding was kept.'));
  if (o.rejected.length > 0) out.push(tn(o.rejected.length, { one: '{count} finding was refused by the check.', other: '{count} findings were refused by the check.' }));
  out.push(...answerSentences(o));
  return out;
}

/** The name of a problem a finding names. */
export function problemLabel(p: CodebookProblem): string {
  switch (p) {
    case 'overlap':
      return t('Codes that overlap');
    case 'thin':
      return t('Too thin to apply');
    case 'no_limits':
      return t('Limits that leave room');
    case 'unclear':
      return t('Unclear');
  }
}

/** One gap rules found. */
export function gapLabel(g: CodebookGap): string {
  return g.problem === 'no_definition' ? t('{name} has no definition.', { name: g.code_name }) : t('{name} says nothing about when not to use it.', { name: g.code_name });
}

/** One refused finding. */
export function refusedFindingLine(r: { number: number; code?: string | null; why: string }): string {
  return t('Finding {number}: {why}.', { number: r.number, why: r.why });
}
