import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { AiAnswerOutcome, AiPacket, AiRunRow, ComparedRow, ReviewItem, ReviewPacket } from '../types';
import { compareFilter, emptyAiSetup, emptyReviewSetup, judgmentRank, outcomeSentences, packetArgs, packetSentences, pickComparison, reviewArgs, reviewFilter, reviewOutcomeSentences, reviewSentences, runLine, runName, shareOf, splitAt, wordings } from './ai';

const packet = (patch: Partial<AiPacket> = {}): AiPacket => ({
  run_id: 3,
  prompt: 'text',
  passages: 12,
  characters: 3400,
  codes: [
    { id: 1, name: 'Cost' },
    { id: 2, name: 'Access' },
  ],
  left_out: { documents_not_shared: 0, passages_not_shared: 0, already_coded: 0, too_long: 0, pictures: 0, codes: [] },
  more_after: 0,
  next_skip: 12,
  ...patch,
});

test('the form is complete by default and becomes a small request', () => {
  assert.deepEqual(packetArgs(emptyAiSetup()), { args: { only_uncoded: true, limit: 40 } });
  assert.deepEqual(packetArgs({ ...emptyAiSetup(), scope: 'documents', sourceIds: [4, 5], codeIds: [1], onlyUncoded: false, limit: ' 25 ', skip: 40 }), {
    args: { only_uncoded: false, source_ids: [4, 5], limit: 25, code_ids: [1], skip: 40 },
  });
  assert.deepEqual(packetArgs({ ...emptyAiSetup(), scope: 'case', caseId: 7, limit: '' }), { args: { only_uncoded: true, case_id: 7, limit: 40 } });
});

test('the form says what is missing or out of range', () => {
  assert.match((packetArgs({ ...emptyAiSetup(), scope: 'documents' }) as { problem: string }).problem, /at least one document/);
  assert.match((packetArgs({ ...emptyAiSetup(), scope: 'case' }) as { problem: string }).problem, /Choose a case/);
  for (const bad of ['0', '201', '2.5', 'many', '-3']) {
    assert.match((packetArgs({ ...emptyAiSetup(), limit: bad }) as { problem: string }).problem, /from 1 to 200/, bad);
  }
});

test('a packet is described by what it holds and what was kept out', () => {
  assert.deepEqual(packetSentences(packet()), ['The packet has 12 passages and 2 codes (Cost, Access), 3,400 characters in all.']);
  assert.deepEqual(packetSentences(packet({ codes: [], passages: 1, characters: 80 })), ['The packet has 1 passage, 80 characters in all.']);
  const s = packetSentences(
    packet({
      passages: 1,
      codes: [{ id: 1, name: 'Cost' }],
      characters: 1,
      more_after: 1,
      left_out: { documents_not_shared: 1, passages_not_shared: 2, already_coded: 1, too_long: 1, pictures: 2, codes: ['Secret'] },
    }),
  );
  assert.deepEqual(s, [
    'The packet has 1 passage and 1 code (Cost), 1 character in all.',
    '1 document marked do not share was left out.',
    '2 passages marked do not share were left out.',
    '1 passage you have already coded was left out.',
    '1 passage too long to quote exactly was left out.',
    '2 pictures were left out, because a packet carries words only.',
    '1 code may not be sent and was left out: Secret.',
    '1 more passage could go in another packet.',
  ]);
});

test('an answer is described by what passed, what was refused, and what repeated earlier work', () => {
  const outcome = (patch: Partial<AiAnswerOutcome>): AiAnswerOutcome => ({ run_id: 1, packet_id: 1, answers: 1, same_as: null, read: 0, suggested: 0, rejected: [], already_coded: 0, already_waiting: 0, batch: null, ...patch });
  assert.deepEqual(outcomeSentences(outcome({})), ['The answer held no suggestions.']);
  assert.deepEqual(outcomeSentences(outcome({ read: 2, suggested: 0, rejected: [{ number: 1, passage: 'P1', code: 'Cost', why: 'x' }, { number: 2, passage: 'P2', code: 'Cost', why: 'y' }] })), [
    'The answer held 2 suggestions.',
    'None passed the check, so nothing was sent to the review queue.',
    '2 suggestions were refused by the check.',
  ]);
  assert.deepEqual(outcomeSentences(outcome({ read: 5, suggested: 1, already_coded: 1, already_waiting: 2, batch: 'ai-ab12' })), [
    'The answer held 5 suggestions.',
    '1 suggestion passed the check and is waiting in the review queue. Nothing is coded until you accept it.',
    '1 suggestion repeated coding you already did and was left out.',
    '2 suggestions were already waiting in the review queue and were left out.',
  ]);
});

test('a run is one line in the log', () => {
  const run: AiRunRow = { id: 4, route: 'packet', model: 'Test Bot', created_at: '', answered: false, passages: 12, codes: 2, read: 0, suggested: 0, checker_rejected: 0, pending: 0, accepted: 0, rejected: 0, prompt_hash: '', batch: null };
  assert.equal(runLine(run), '12 passages and 2 codes sent; no answer pasted yet');
  assert.equal(runName(run), 'Packet 4, not answered yet');
  const done = { ...run, answered: true, read: 5, suggested: 4, checker_rejected: 1, accepted: 2, rejected: 1, pending: 1 };
  assert.equal(runLine(done), '4 suggestions sent to the review queue, 1 refused by the check, 2 accepted, 1 rejected, 1 waiting');
  assert.equal(runName(done), 'Packet 4, answered by Test Bot');
});

const run = (id: number, patch: Partial<AiRunRow> = {}): AiRunRow => ({
  id, route: 'packet', model: 'Bot', created_at: '', answered: true, passages: 3, codes: 2, read: 2, suggested: 2, checker_rejected: 0, pending: 2, accepted: 0, rejected: 0, prompt_hash: '', batch: null, task: 'code_with_codebook', answer_of: null, ...patch,
});

test('a further answer says how many the packet has, and when it is the same text as another', () => {
  const o: AiAnswerOutcome = { run_id: 2, packet_id: 1, answers: 2, same_as: 'Alpha', read: 0, suggested: 0, rejected: [], already_coded: 0, already_waiting: 0, batch: null };
  assert.deepEqual(outcomeSentences(o).slice(1), ['This packet now has 2 answers.', 'This answer is word for word the same as the one from Alpha. Check that you did not paste the same text twice.']);
});

test('a further answer is named by its packet, and a second look has a line of its own', () => {
  assert.equal(runName(run(9, { answer_of: 4 })), 'Packet 4, answered by Bot');
  assert.equal(runLine(run(5, { task: 'review_codings', passages: 10, suggested: 8, checker_rejected: 1 })), '8 of 10 codings judged, 1 refused by the check');
  assert.equal(runLine(run(5, { task: 'review_codings', passages: 1, answered: false })), '1 coding sent for a second look; no answer pasted yet');
});

test('the packet to compare is the one chosen, or the newest with several answers', () => {
  const runs = [run(9), run(8, { answer_of: 4 }), run(7, { answered: false }), run(6, { task: 'review_codings' }), run(4), run(2)];
  assert.equal(pickComparison(runs, null), 4);
  assert.equal(pickComparison(runs, 2), 2);
  assert.equal(pickComparison(runs, 6), 4, 'a second look is not a packet whose codings can be compared');
  assert.equal(pickComparison([run(9), run(2)], null), 9);
  assert.equal(pickComparison([run(7, { answered: false })], null), null);
});

const voice = (run_id: number, quote: string, proposal_id: number | null, waiting = true) => ({ run_id, quote, reason: '', proposal_id, waiting });
const row = (patch: Partial<ComparedRow>): ComparedRow => ({ passage: 'P1', text: 'Fares are too high.', code_id: 1, code_name: 'Cost', status: 'pending', voices: [], place: null, source_name: '', ...patch });

test('answers that quoted the same words are one wording, and each wording is accepted from a run that gave it', () => {
  const r = row({ voices: [voice(1, 'too high', 5), voice(2, 'Fares', 6), voice(3, 'too high', 5)] });
  assert.deepEqual(wordings(r).map((w) => [w.quote, w.voices.map((v) => v.run_id), w.accept]), [['too high', [1, 3], 1], ['Fares', [2], 2]]);
  assert.equal(wordings(row({ voices: [voice(1, 'x', 5, false)] }))[0].accept, null, 'a wording that was decided cannot be accepted again');
  assert.equal(compareFilter(r, 'every', 3), true);
  assert.equal(compareFilter(r, 'some', 4), true);
  assert.equal(compareFilter(row({ status: 'accepted' }), 'pending', 1), false);
});

test('a passage is divided at the words quoted, and is meant whole when they are not found', () => {
  assert.deepEqual(splitAt('Fares are too high.', 'too  high'), { before: 'Fares are ', words: 'too high', after: '.' });
  assert.deepEqual(splitAt('Fares are too high.', ''), { before: '', words: 'Fares are too high.', after: '' });
  assert.deepEqual(splitAt('Fares are too high.', 'nowhere'), { before: '', words: 'Fares are too high.', after: '' });
  assert.deepEqual(splitAt('', 'too high'), { before: '', words: 'too high', after: '' });
});

test('what two models share is told with the number it is a share of', () => {
  assert.equal(shareOf({ a: 1, b: 2, both: 1, only_a: 1, only_b: 1 }), '33% of 3');
  assert.equal(shareOf({ a: 1, b: 2, both: 0, only_a: 0, only_b: 0 }), 'nothing to compare');
});

test('a second look is asked for with a small request, and told in plain sentences', () => {
  assert.deepEqual(reviewArgs(emptyReviewSetup()), { args: { limit: 40 } });
  assert.match((reviewArgs({ ...emptyReviewSetup(), limit: '0' }) as { problem: string }).problem, /how many codings/);
  assert.match((reviewArgs({ ...emptyReviewSetup(), scope: 'documents' }) as { problem: string }).problem, /at least one document/);
  const p: ReviewPacket = { run_id: 1, prompt: '', codings: 2, characters: 900, codes: [{ id: 1, name: 'Cost' }], left_out: { documents_not_shared: 0, codings_not_shared: 1, too_long: 1, pictures: 0, codes: [] }, more_after: 1, next_skip: 2 };
  assert.deepEqual(reviewSentences(p), ['The packet has 2 codings with 1 code (Cost), 900 characters in all.', '1 coding on words marked do not share was left out.', '1 coding of a very long passage was left out.', '1 more coding could go in another packet.']);
  assert.deepEqual(reviewOutcomeSentences({ run_id: 1, packet_id: 1, read: 2, matches: 1, mismatches: 0, questionable: 1, rejected: [], not_judged: 1, answers: 1, same_as: null }), ['The model called 1 a match, 0 a mismatch, and 1 questionable. No coding was changed.', '1 coding was not judged.']);
});

test('the codings a model doubted come first, until they are dealt with', () => {
  const item = (state: ReviewItem['state'], ...said: ReviewItem['voices'][number]['judgment'][]): ReviewItem => ({ item: 'C1', coding_id: 1, code_id: 1, code_name: 'Cost', now_code: null, state, source_id: 1, source_name: '', start: 0, end: 1, text: '', voices: said.map((judgment, i) => ({ run_id: i, judgment, reason: '' })) });
  assert.deepEqual([item('open', 'match', 'mismatch'), item('open', 'questionable'), item('open'), item('open', 'match')].map(judgmentRank), [0, 1, 2, 3]);
  assert.equal(reviewFilter(item('open', 'match', 'questionable'), 'doubtful'), true);
  assert.equal(reviewFilter(item('open', 'match'), 'doubtful'), false);
  assert.equal(reviewFilter(item('kept', 'mismatch'), 'doubtful'), false);
  assert.equal(reviewFilter(item('kept', 'mismatch'), 'done'), true);
});
