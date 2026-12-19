import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { AiAnswerOutcome, AiPacket, AiRunRow, ComparedRow, ReviewItem, ReviewPacket, SummaryAnswer, SummaryPacket } from '../types';
import { emptyProposeSetup, proposeArgs, proposeOutcomeSentences, proposeSentences, refusedProposeLine, codebookArgs, codebookOutcomeSentences, codebookSentences, emptyCodebookSetup, gapLabel, problemLabel, refusedFindingLine, compareFilter, emptyAiSetup, emptyReviewSetup, emptySummarySetup, refusedLine, summaryArgs, summaryOutcomeSentences, summarySentences, summaryText, judgmentRank, outcomeSentences, packetArgs, packetSentences, pickComparison, reviewArgs, reviewFilter, reviewOutcomeSentences, reviewSentences, runLine, runName, shareOf, splitAt, wordings } from './ai';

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

test('a whole document is a request of its own, in parts of a size the person may choose', () => {
  const whole = { ...emptyAiSetup(), whole: true, scope: 'documents' as const, onlyUncoded: false, limit: '5' };
  assert.match((packetArgs(whole) as { problem: string }).problem, /Choose the document/);
  assert.deepEqual(packetArgs({ ...whole, documentId: 4 }), { args: { document_id: 4, part_characters: 60000 } });
  assert.deepEqual(packetArgs({ ...whole, documentId: 4, partSize: '20,000', codeIds: [1], skip: 31 }), { args: { document_id: 4, part_characters: 20000, code_ids: [1], skip: 31 } });
  for (const bad of ['4999', '300001', 'lots']) {
    assert.match((packetArgs({ ...whole, documentId: 4, partSize: bad }) as { problem: string }).problem, /from 5,000 to 300,000/, bad);
  }
  const one = packetSentences(packet({ passages: 31, document: { source_id: 4, name: 'Long talk', part: 1, parts: 1 } }));
  assert.equal(one[0], 'The packet holds the whole of Long talk, in order: 31 passages.');
  const part = packetSentences(packet({ passages: 9, more_after: 22, document: { source_id: 4, name: 'Long talk', part: 1, parts: 3 } }));
  assert.equal(part[0], 'The packet holds part 1 of 3 of Long talk, in order: 9 passages.');
  assert.ok(part.includes('The rest of the document goes in the next parts, each a packet of its own.'), part.join(' | '));
  assert.ok(!part.some((s) => s.includes('could go in another packet')), part.join(' | '));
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

test('a summary asks for one code, and for one coder only when that is chosen', () => {
  assert.match((summaryArgs(emptySummarySetup(), 3) as { problem: string }).problem, /Choose the code/);
  assert.deepEqual(summaryArgs({ ...emptySummarySetup(), codeId: 9 }, 3), { args: { code_id: 9, limit: 40 } });
  assert.deepEqual(summaryArgs({ ...emptySummarySetup(), codeId: 9, onlyMine: true, scope: 'case', caseId: 2, limit: '10', skip: 10 }, 3), { args: { code_id: 9, case_id: 2, limit: 10, coder_id: 3, skip: 10 } });
  assert.match((summaryArgs({ ...emptySummarySetup(), codeId: 9, limit: '201' }, 3) as { problem: string }).problem, /how many passages/);
});

test('a summary packet and its answer are told in plain sentences', () => {
  const p: SummaryPacket = { run_id: 1, prompt: '', code_id: 9, code_name: 'Cost', search: null, compare_by: null, groups: [], passages: 12, characters: 2000, left_out: { documents_not_shared: 1, passages_not_shared: 0, too_long: 2, pictures: 0 }, more_after: 3, next_skip: 12 };
  assert.deepEqual(summarySentences(p), ['The packet has 12 passages coded Cost, 2,000 characters in all.', '1 document marked do not share was left out.', '2 passages too long to quote exactly were left out.', '3 more passages could go in another packet.']);
  assert.deepEqual(summaryOutcomeSentences({ run_id: 1, packet_id: 1, read: 4, points: 3, quotes: 5, rejected: [{ number: 4, passage: '', code: '', why: 'x' }], answers: 1, same_as: null }), ['3 points were kept, with 5 quotations found word for word in the passages. Nothing in the project was changed.', '1 thing was refused by the check.']);
  assert.deepEqual(summaryOutcomeSentences({ run_id: 1, packet_id: 1, read: 2, points: 0, quotes: 0, rejected: [], answers: 2, same_as: null }), ['No point was kept: none had a quotation that was found word for word in the passages.', 'This packet now has 2 answers.']);
  assert.equal(refusedLine({ number: 2, passage: 'P4', why: 'not there' }), 'Point 2, passage P4: not there.');
  assert.equal(refusedLine({ number: 3, passage: '', why: 'no quote' }), 'Point 3: no quote.');
  assert.equal(runLine({ ...run(5), task: 'summarize_code', passages: 12, suggested: 4, checker_rejected: 0 }), 'A summary of 12 passages in 4 points');
});

test('a summary copied as text names the model and each quotation\'s document', () => {
  const a: SummaryAnswer = { run_id: 1, label: 'Bot', model: 'Bot 2', created_at: '', refused: [], points: [{ point: 'Fares are too dear.', groups: [], quotes: [{ item: 'P1', group: null, text: 'I cannot pay it', source_id: 1, source_name: 'Riders', start: 0, end: 15, exact: true }] }] };
  assert.equal(summaryText({ code_name: 'Cost', passages: 2 }, a), 'Summary of 2 passages coded Cost, written by Bot 2. Every quotation was checked word for word against the documents; the points are the model’s reading, not checked.\n\n- Fares are too dear.\n    “I cannot pay it” (Riders)');
  // A comparison of a search names the groups, each point's groups and each quotation's group.
  const g: SummaryAnswer = { ...a, points: [{ point: 'Only the young find it dear.', groups: ['B'], quotes: [{ ...a.points[0].quotes[0], group: 'B' }] }] };
  const s = { code_name: '', passages: 4, search: 'fare', compare_by: { applies_to: 'case' as const, name: 'Age' }, groups: [{ label: 'A', value: 'Over 60', passages: 2 }, { label: 'B', value: 'Under 30', passages: 2 }] };
  assert.equal(summaryText(s, g), 'Summary of 4 passages found by the search “fare”, written by Bot 2. Every quotation was checked word for word against the documents; the points are the model’s reading, not checked.\nGroups by Age: A = Over 60, B = Under 30.\n\n- [B] Only the young find it dear.\n    “I cannot pay it” (Riders; B)');
});

test('a summary of a search, compared by a variable, asks for the words and says what the groups are', () => {
  assert.match((summaryArgs({ ...emptySummarySetup(), basis: 'search' }, 3) as { problem: string }).problem, /words to search for/);
  assert.deepEqual(summaryArgs({ ...emptySummarySetup(), basis: 'search', search: ' fare ', codeId: 9, onlyMine: true, compareBy: 'case:Age' }, 3), { args: { search: 'fare', compare_by: { applies_to: 'case', name: 'Age' }, limit: 40 } });
  const p: SummaryPacket = { run_id: 1, prompt: '', code_id: null, code_name: '', search: 'fare', compare_by: { applies_to: 'case', name: 'Age' }, groups: [{ label: 'A', value: 'Over 60', passages: 2 }, { label: 'B', value: 'Under 30', passages: 1 }], passages: 3, characters: 300, left_out: { documents_not_shared: 0, passages_not_shared: 0, too_long: 0, pictures: 0, no_group: 1, two_groups: 0 }, more_after: 0, next_skip: 40 };
  assert.deepEqual(summarySentences(p), ['The packet has 3 passages found by the search “fare”, 300 characters in all.', 'They are compared across 2 groups by Age: A, Over 60 (2 passages); B, Under 30 (1 passage).', '1 passage where Age has no value was left out.']);
});

test('a check of the codebook asks for a branch and examples only when chosen', () => {
  assert.deepEqual(codebookArgs(emptyCodebookSetup()), {});
  assert.deepEqual(codebookArgs({ branch: 4, examples: true }), { parent_id: 4, examples: true });
});

test('a codebook packet and its answer are told in plain sentences', () => {
  const p = { run_id: 1, prompt: 'x', codes: 14, characters: 3000, examples: 0, left_out: ['Health', 'Names'], gaps: [] };
  assert.deepEqual(codebookSentences(p), ['The packet has 14 codes, 3,000 characters in all.', 'It holds no passage of any document.', '2 codes marked do not share or not for AI were left out: Health, Names.']);
  assert.equal(codebookSentences({ ...p, examples: 1, left_out: [] })[1], 'It holds 1 coded passage as examples of how the codes were used.');
  assert.deepEqual(codebookOutcomeSentences({ run_id: 1, packet_id: 1, read: 5, findings: 3, rejected: [{ number: 2, passage: '', code: 'C9', why: 'x' }], answers: 1, same_as: null }), ['3 findings were kept. Nothing in the codebook was changed; each finding waits for you to read it.', '1 finding was refused by the check.']);
  assert.deepEqual(codebookOutcomeSentences({ run_id: 1, packet_id: 1, read: 0, findings: 0, rejected: [], answers: 1, same_as: null }), ['The model found nothing to say about the codebook.']);
  assert.equal(refusedFindingLine({ number: 2, code: 'C9', why: 'there is no code "C9" in the packet' }), 'Finding 2: there is no code "C9" in the packet.');
  assert.equal(problemLabel('overlap'), 'Codes that overlap');
  assert.equal(gapLabel({ code_id: 1, code_name: 'Cost', problem: 'no_limits' }), 'Cost says nothing about when not to use it.');
  assert.equal(runLine({ ...run(5), task: 'check_codebook', passages: 14, suggested: 3, checker_rejected: 2 }), '3 findings about 14 codes, 2 refused by the check');
  assert.equal(runLine({ ...run(5), task: 'check_codebook', answered: false, passages: 14 }), '14 codes sent for a check of the codebook; no answer pasted yet');
  assert.equal(runLine({ ...run(5), task: 'split_code', passages: 40, suggested: 3, checker_rejected: 1 }), '3 narrower codes proposed from 40 passages, 1 refused by the check');
  assert.equal(runLine({ ...run(5), task: 'split_code', answered: false, passages: 1 }), '1 passage of one code sent to be split; no answer pasted yet');
});

test('a packet that asks for codes says what it holds, and what came of the answer', () => {
  assert.deepEqual(proposeArgs(emptyProposeSetup()), { args: { only_uncoded: true, tell_codes: true, limit: 40 } });
  assert.deepEqual(proposeArgs({ ...emptyProposeSetup(), scope: 'case', caseId: 4, tellCodes: false, onlyUncoded: false, limit: '12', skip: 40 }), { args: { only_uncoded: false, tell_codes: false, case_id: 4, limit: 12, skip: 40 } });
  assert.match((proposeArgs({ ...emptyProposeSetup(), scope: 'documents' }) as { problem: string }).problem, /at least one document/);
  const left = { documents_not_shared: 0, passages_not_shared: 0, already_coded: 3, too_long: 0, pictures: 0, codes: [] };
  assert.deepEqual(proposeSentences({ run_id: 1, prompt: '', characters: 900, passages: 12, told_codes: 4, left_out: left, more_after: 0, next_skip: 12 }), ['The packet has 12 passages and the names of 4 codes you have already, 900 characters in all.', '3 passages you have already coded were left out.']);
  assert.equal(proposeSentences({ run_id: 1, prompt: '', characters: 900, passages: 12, told_codes: 0, left_out: { ...left, already_coded: 0 }, more_after: 0, next_skip: 12 })[0], 'The packet has 12 passages, 900 characters in all, and nothing of your codebook.');
  assert.deepEqual(proposeOutcomeSentences({ run_id: 2, packet_id: 1, read: 4, codes: 2, quotes: 3, rejected: [{ number: 3, passage: 'P5', code: 'Crowding', why: 'x' }], answers: 2, same_as: null }), ['2 codes were kept, with 3 quotations found word for word in the passages. Nothing in the codebook was changed: a code is made only when you choose it below.', '1 thing was refused by the check.', 'This packet now has 2 answers.']);
  assert.equal(refusedProposeLine({ number: 3, passage: 'P5', code: 'Crowding', why: 'not there' }), 'Code 3 (Crowding), passage P5: not there.');
  assert.equal(runLine({ ...run(7), task: 'propose_codes', passages: 30, suggested: 6, checker_rejected: 2 }), '6 codes proposed from 30 passages, 2 refused by the check');
});
