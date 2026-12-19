// The AI Assistant by prompt packet: building a packet from chosen documents and codes, reading its exact text, pasting an answer back,
// what the check refuses, the suggestions waiting in the review queue as AI suggestions (and one undo for a decision), the AI use log
// with its methods sentence, a document and a code kept out, AI switched off, two models' answers to one packet side by side, a second
// look at codings already made, and a summary of a code whose quotations are checked. Nothing here talks to a model: the "answer" is typed.
// The documents and codes are the check's own, so nothing depends on what earlier steps left in the project.

import fs from 'node:fs';
import path from 'node:path';

const RIDERS = 'Fares are too high for me.\n\nThe stop is far from my house.\n\nI love the new buses.\n';
const PRIVATE = 'Private words that must stay on this computer.\n';
const TRIPS = ['The fare went up again.', 'A pass costs too much.', 'Tickets are dear for students.', 'The bus was late twice.', 'I waited forty minutes.', 'The timetable is wrong.'];

export async function runAi(ctx, api) {
  const { h, rpc, workDir } = ctx;
  const { page, S, axe, codeRow, waitStatus } = api;

  const sourceNamed = async (name) => (await rpc('source.list')).find((s) => s.name === name);
  const codeNamed = async (name) => (await rpc('code.list')).find((c) => c.name === name);
  const tabs = () => page.getByRole('tablist', { name: 'AI Assistant' });
  const radio = (label) => page.locator('label').filter({ hasText: label });
  const packetText = () => page.getByTestId('ai-packet-text');
  /** The suggestions from an AI that wait in the queue (Auto Code's own suggestions from an earlier step may be waiting too). */
  const aiWaiting = async () => (await rpc('proposal.list', { status: 'pending' })).filter((q) => q.origin === 'ai');

  /** Opens the page from the AI tab of the ribbon. */
  async function open(half) {
    if (!(await page.getByRole('heading', { level: 2, name: 'AI Assistant' }).isVisible())) {
      await page.getByRole('tab', { name: 'AI', exact: true }).click();
      await page.getByRole('button', { name: 'AI Assistant', exact: true }).click();
      await page.getByRole('heading', { level: 2, name: 'AI Assistant' }).waitFor();
    }
    await tabs().getByRole('tab', { name: { log: /^AI use log/, compare: 'Compare answers', review: 'Check my coding', summary: 'Summarize a code', codebook: 'Check the codebook', split: 'Split a code', propose: 'Propose codes' }[half] ?? 'Prompt packet' }).click();
  }

  /** Waits (a few seconds at most) for something the engine or the page must come to say. */
  async function until(test, what) {
    for (let i = 0; i < 50; i++) {
      if (await test()) return;
      await page.waitForTimeout(100);
    }
    h.check(false, `timed out waiting for ${what}`);
  }

  /** Picks from one of the form's pickers: the button that opens it, the name of its list, and the names to leave checked. */
  async function pick(buttonName, dialogName, ...names) {
    await page.getByRole('button', { name: buttonName }).click();
    const dialog = page.getByRole('dialog', { name: dialogName });
    await dialog.waitFor();
    await dialog.getByRole('button', { name: 'None' }).click();
    for (const n of names) await dialog.locator('label').filter({ has: page.getByRole('checkbox', { name: n, exact: true }) }).click();
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
  }

  await S('the AI Assistant opens from the AI tab of the ribbon and says that it sends nothing itself', async () => {
    for (const [file, text] of [['ai-riders.txt', RIDERS], ['ai-private.txt', PRIVATE]]) fs.writeFileSync(path.join(workDir, file), text, 'utf8');
    await rpc('import.run', { path: path.join(workDir, 'ai-riders.txt') });
    await rpc('import.run', { path: path.join(workDir, 'ai-private.txt') });
    if (!(await codeNamed('AI cost'))) await rpc('code.add', { name: 'AI cost', definition: 'Talk about money.', inclusion_criteria: 'prices or fares come up' });
    if (!(await codeNamed('AI access'))) await rpc('code.add', { name: 'AI access' });
    await page.reload();
    await open('packet');
    const names = (await tabs().getByRole('tab').allTextContents()).map((t) => t.trim());
    h.equal(names, ['Prompt packet', 'Compare answers', 'Check my coding', 'Summarize a code', 'Check the codebook', 'Split a code', 'Propose codes', 'AI use log'], 'the eight parts; nothing has been built yet');
    const main = await page.getByRole('main').innerText();
    h.check(/does not connect to any AI service/.test(main), 'it says that PrismQDA does not connect to an AI service');
    h.check(/Nothing is coded until you accept it/.test(main), 'and that nothing is coded until a suggestion is accepted');
    h.equal(await page.getByTestId('ai-packet').count(), 0, 'no packet is shown before one is built');
    await axe('the AI Assistant before a packet is built');
  });

  await S('a document marked as one that must never be sent can be marked, and the mark is in the project', async () => {
    await page.getByTestId('ai-private').locator('summary').click();
    await page.locator('label').filter({ has: page.getByRole('checkbox', { name: 'Never send ai-private' }) }).click();
    await until(async () => (await sourceNamed('ai-private')).do_not_share, 'the mark to reach the engine');
    await page.getByTestId('ai-private').locator('summary').filter({ hasText: '(1 marked)' }).waitFor();
    h.equal((await sourceNamed('ai-private')).do_not_share, true, 'the engine has the mark');
    h.equal((await sourceNamed('ai-riders')).do_not_share, false, 'and only on that document');
    await axe('the AI Assistant with a document kept back');
  });

  await S('a packet is built from chosen documents and codes, and its exact text is on the screen', async () => {
    await radio('Documents I choose').click();
    await pick(/^Documents to send:/, 'Documents to send', 'ai-riders');
    await pick(/^Codes to ask about:/, 'Codes to ask about', 'AI cost', 'AI access');
    await page.getByTestId('ai-build').click();
    await packetText().waitFor();
    const text = await packetText().inputValue();
    h.check(text.includes('[P1] Fares are too high for me.\n[P2] The stop is far from my house.\n[P3] I love the new buses.'), `the passages are in the packet, one line each: ${text.slice(text.indexOf('PASSAGES'), text.indexOf('PASSAGES') + 120).replace(/\n/g, ' | ')}`);
    h.check(text.includes('- AI cost: Talk about money. Use it when: prices or fares come up.') && text.includes('- AI access\n'), 'and the codes with what each means');
    h.check(!text.includes('Private words'), 'a document marked never to be sent is not in it');
    const facts = (await page.getByTestId('ai-packet-facts').locator('li').allTextContents()).map((t) => t.trim());
    h.check(/^The packet has 3 passages and 2 codes \(AI cost, AI access\), [\d,]+ characters in all\.$/.test(facts[0]), `it says what it holds: ${facts[0]}`);
    h.check(/Nothing has left your computer/.test(await page.getByTestId('ai-nothing-sent').innerText()), 'and that nothing has left the computer');
    h.equal((await rpc('proposal.list')).filter((q) => q.origin === 'ai').length, 0, 'no AI suggestion is in the review queue');
    h.equal((await rpc('coding.list', { source_id: (await sourceNamed('ai-riders')).id })).length, 0, 'and nothing is coded');
    const runs = await rpc('ai.runs');
    h.equal([runs.length, runs[0].answered, runs[0].route], [1, false, 'packet'], 'the run is kept at once, with no answer yet');
    await page.screenshot({ path: `${ctx.shots}/ai-packet.png`, fullPage: true });
    await axe('the AI Assistant with a packet');
  });

  await S('the answer is checked and only what passes goes to the review queue; what is refused is told', async () => {
    const send = page.getByTestId('ai-send');
    h.equal(await send.isDisabled(), true, 'sending waits for a model name and an answer');
    await page.getByLabel('Which model gave this answer').fill('Test Bot 1');
    h.equal(await send.isDisabled(), true, 'a model name alone is not enough');
    const answer = [
      'Sure! Here is my answer [as you asked]:',
      '```json',
      JSON.stringify([
        { passage: 'P1', code: 'AI cost', quote: 'too high', reason: 'The rider talks about fares.' },
        { passage: 'P2', code: 'ai access', quote: '', reason: 'Distance to the stop.' },
        { passage: 'P3', code: 'AI cost', quote: 'invented words that are not there', reason: 'Made up.' },
        { passage: 'P1', code: 'Joy', quote: 'Fares', reason: 'No such code.' },
      ]),
      '```',
    ].join('\n');
    await page.getByLabel(/^The model.s answer$/).fill(answer);
    await send.click();
    await page.getByTestId('ai-outcome').waitFor();
    const facts = (await page.getByTestId('ai-outcome').locator('li').allTextContents()).map((t) => t.trim());
    h.equal(facts[0], 'The answer held 4 suggestions.', 'it says how many suggestions the answer held');
    h.check(/^2 suggestions passed the check and are waiting in the review queue\./.test(facts[1]), `and how many passed: ${facts[1]}`);
    h.equal(facts[2], '2 suggestions were refused by the check.', 'and how many were refused');
    const refused = (await page.getByTestId('ai-refused').locator('li').allTextContents()).map((t) => t.trim());
    h.check(/not in passage P3, word for word/.test(refused[0]) && /Joy/.test(refused[1]), `with the reason for each: ${refused.join(' | ')}`);
    const queue = await aiWaiting();
    h.equal(queue.map((q) => [q.origin, q.text]).sort(), [['ai', 'The stop is far from my house.'], ['ai', 'too high']].sort(), 'two AI suggestions wait, with the quoted words and the whole passage');
    h.equal((await rpc('coding.list', { source_id: (await sourceNamed('ai-riders')).id })).length, 0, 'nothing is coded until a person decides');
    const run = (await rpc('ai.runs'))[0];
    h.equal([run.model, run.answered, run.suggested, run.checker_rejected], ['Test Bot 1', true, 2, 2], 'the run keeps the model and the counts');
    await axe('the AI Assistant after an answer');
  });

  await S('the suggestions are in the review queue as AI suggestions, and one undo takes a decision back', async () => {
    await page.getByTestId('ai-review').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByTestId('ac-row').first().waitFor();
    h.equal(await page.getByTestId('ac-ai-badge').count(), 2, 'both rows say they are AI suggestions');
    // An Auto Code suggestion from an earlier group may wait in the queue too, so the first row with the AI mark is read.
    const meta = await page.getByTestId('ac-row').filter({ has: page.getByTestId('ac-ai-badge') }).first().innerText();
    h.check(/AI suggestion \(Test Bot 1\)/.test(meta), `and say which model: ${meta.replace(/\s+/g, ' ').slice(0, 160)}`);
    const row = page.getByTestId('ac-row').filter({ hasText: 'too high' });
    await row.getByTestId('ac-accept').click();
    await page.getByTestId('ac-result').waitFor();
    const source = await sourceNamed('ai-riders');
    const codings = await rpc('coding.list', { source_id: source.id });
    h.equal(codings.map((c) => c.origin), ['ai_suggestion_accepted'], 'accepting makes a coding that remembers it came from an AI suggestion');
    h.check(codings[0].ai_run_id !== null && codings[0].ai_run_id !== undefined, 'and from which run');
    await page.getByTestId('ac-undo').click();
    await page.waitForFunction(() => !document.querySelector('[data-testid=ac-result]'));
    h.equal((await rpc('coding.list', { source_id: source.id })).length, 0, 'one undo takes the acceptance back');
    h.equal((await aiWaiting()).length, 2, 'and the suggestion waits again');
    await axe('the review queue with AI suggestions');
  });

  await S('the AI use log lists the run, shows the exact packet and answer, and writes the sentence for a methods section', async () => {
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    const line = await page.getByTestId('ai-run').first().innerText();
    h.check(/Packet \d+, answered by Test Bot 1/.test(line) && /2 suggestions sent to the review queue/.test(line) && /2 refused by the check/.test(line) && /2 waiting/.test(line), `the run is told in one line: ${line.replace(/\s+/g, ' ')}`);
    await page.getByTestId('ai-run').first().click();
    const detail = page.getByTestId('ai-run-detail');
    await detail.getByLabel('The packet, exactly as it was built').waitFor();
    h.check((await detail.getByLabel('The packet, exactly as it was built').inputValue()).includes('[P1] Fares are too high for me.'), 'the packet is there exactly as it was built');
    h.check((await detail.getByLabel('The answer, exactly as it was pasted').inputValue()).includes('invented words that are not there'), 'and the answer exactly as it was pasted');
    h.check(/SHA-256/.test(await detail.innerText()), 'with a fingerprint of the packet');
    const paragraph = await page.getByLabel('Statement about AI use').inputValue();
    h.check(/only through prompt packets/.test(paragraph) && /Test Bot 1/.test(paragraph) && /the program sent nothing itself/.test(paragraph), `the methods sentence says what was done: ${paragraph.slice(0, 120)}`);
    h.check(!paragraph.includes('—'), 'and has no em dashes');
    await detail.getByTestId('ai-run-queue').click();
    await page.getByTestId('autocode-queue').waitFor();
    h.check(true, 'the run opens its suggestions in the review queue');
    await open('log');
    await axe('the AI use log');
  });

  await S('a second packet can go on from where the first stopped, and a run with no answer can be answered later', async () => {
    await open('packet');
    await page.getByLabel('How many passages').fill('2');
    await page.getByTestId('ai-build').click();
    await page.getByTestId('ai-next').waitFor();
    h.check(/\[P1\] Fares are too high/.test(await packetText().inputValue()), 'the first two passages go in the packet');
    h.check(/1 more passage could go in another packet/.test(await page.getByTestId('ai-packet-facts').innerText()), 'it says one more could go in another');
    await page.getByTestId('ai-next').click();
    await page.waitForFunction(() => /\[P1\] I love the new buses\./.test(document.querySelector('[data-testid=ai-packet-text]')?.value ?? ''));
    h.check(true, 'the next packet starts at the passage after the first two, and its labels start again at P1');
    h.equal((await rpc('ai.runs')).length, 3, 'each packet is a run of its own');
    // Leaving the page and coming back keeps the packet; the log offers to answer a run that has no answer.
    await open('log');
    await page.getByTestId('ai-run').first().click();
    await page.getByTestId('ai-run-continue').click();
    await page.getByTestId('ai-packet-text').waitFor();
    h.check(/I love the new buses/.test(await packetText().inputValue()), 'the log opens the unanswered packet on the Prompt packet tab, ready for its answer');
    await page.getByLabel('Which model gave this answer').fill('Test Bot 2');
    await page.getByLabel(/^The model.s answer$/).fill('I am sorry, I cannot help with that.');
    await page.getByTestId('ai-send').click();
    const alert = await page.getByTestId('ai-answer-card').getByRole('alert').innerText();
    h.check(/no list/.test(alert), `an answer with no list is refused and says why: ${alert.replace(/\s+/g, ' ')}`);
    h.equal((await rpc('ai.runs'))[0].answered, false, 'and the packet still waits for its answer');
    await page.getByLabel(/^The model.s answer$/).fill('[]');
    await page.getByTestId('ai-send').click();
    await page.getByTestId('ai-outcome').waitFor();
    h.equal((await page.getByTestId('ai-outcome').locator('li').allTextContents()).map((t) => t.trim()), ['The answer held no suggestions.'], 'an empty list is a valid answer: the model found nothing');
  });

  await S('AI Suggestible turned off in the Codebook Editor keeps a code out of every packet', async () => {
    await page.getByRole('navigation', { name: 'Page' }).getByRole('button', { name: 'Back to the coding workspace' }).click();
    await page.getByRole('tab', { name: 'Code', exact: true }).click();
    await page.getByRole('button', { name: 'Codebook Editor', exact: true }).click();
    await api.editorHeading().waitFor();
    await codeRow('AI access').click();
    const form = page.getByTestId('code-detail');
    const box = form.getByRole('checkbox', { name: /^AI Suggestible/ });
    h.equal(await box.isChecked(), true, 'AI Suggestible is on to begin with');
    await page.locator('label').filter({ has: page.getByRole('checkbox', { name: /^AI Suggestible/ }) }).click();
    h.check(/never put in a prompt packet/.test(await page.getByTestId('prop-ai-note').innerText()), 'turning it off says what it means');
    await form.getByRole('button', { name: 'Save changes' }).click();
    await waitStatus(/Saved the code AI access/);
    h.equal((await codeNamed('AI access')).ai_suggestible, false, 'the engine has it');
    await axe('the Codebook Editor with AI Suggestible off');
    await api.closeDefinition();
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
    await open('packet');
    await pick(/^Codes to ask about:/, 'Codes to ask about');
    await page.getByTestId('ai-build').click();
    // The packet of the step before is still on the page until the new one replaces it: wait for what only the new one says.
    await page.getByTestId('ai-packet-facts').getByText(/was left out: AI access/).waitFor();
    const text = await packetText().inputValue();
    h.check(text.includes('- AI cost') && !text.includes('AI access'), 'a packet built with no codes chosen asks about AI cost but not AI access');
    h.check(/1 code marked do not share or not for AI is never sent/.test(await page.getByTestId('ai-packet-tab').innerText()), 'and the form says one code is held back');
  });

  await S('switching AI off in Settings stops packets for the project, and an undo of the setting puts it back', async () => {
    await page.getByRole('tab', { name: 'View', exact: true }).click();
    await page.getByRole('group', { name: 'Pages' }).getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'AI Assistant' }).click();
    const section = page.getByTestId('settings-section');
    h.check(/never connects to an AI service/.test(await section.innerText()), 'the Settings section says PrismQDA never connects to an AI service');
    const allow = section.getByRole('checkbox', { name: /^Allow prompt packets/ });
    h.equal(await allow.isChecked(), true, 'prompt packets are allowed to begin with');
    await page.locator('label').filter({ has: page.getByRole('checkbox', { name: /^Allow prompt packets/ }) }).click();
    await until(async () => (await rpc('project.info')).ai_mode === 'off', 'the setting to reach the engine');
    h.equal((await rpc('project.info')).ai_mode, 'off', 'the project records it');
    await axe('Settings, AI Assistant, switched off');
    await page.getByTestId('settings-open-ai').click();
    await page.getByTestId('ai-off').waitFor();
    h.equal(await page.getByTestId('ai-build').isDisabled(), true, 'the page says AI is off and the packet cannot be built');
    h.equal((await rpc('ai.runs')).length >= 3, true, 'the record of earlier packets is kept');
    await page.getByTestId('ai-turn-on').click();
    await page.getByTestId('ai-off').waitFor({ state: 'hidden' });
    await until(async () => (await rpc('project.info')).ai_mode === 'packet', 'the setting to reach the engine');
    h.equal((await rpc('project.info')).ai_mode, 'packet', 'allowing packets again turns it back on');
    h.equal(await page.getByTestId('ai-build').isDisabled(), false, 'and the packet can be built');
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });

  await S('two models answer one packet, and each coding is decided once without saying how many models agree', async () => {
    await open('packet');
    await page.getByLabel('How many passages').fill('40');
    await page.getByTestId('ai-build').click();
    await page.getByTestId('ai-packet-facts').getByText(/^The packet has 3 passages/).waitFor();
    const answer = async (model, items) => {
      await page.getByLabel('Which model gave this answer').fill(model);
      await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify(items));
      await page.getByTestId('ai-send').click();
      await page.getByTestId('ai-outcome').waitFor();
    };
    await answer('Model A', [{ passage: 'P1', code: 'AI cost', quote: 'Fares are too high', reason: 'Fares.' }, { passage: 'P3', code: 'AI cost', quote: 'new buses', reason: 'Buses cost money.' }]);
    await page.getByTestId('ai-another').click();
    await page.getByTestId('ai-another-note').waitFor();
    await until(async () => (await page.evaluate(() => document.activeElement?.id)) === 'ai-model', 'the focus to go to the model name');
    await axe('the AI Assistant, adding another answer');
    await answer('Model B', [{ passage: 'P1', code: 'AI cost', quote: 'high for me', reason: 'Too dear for this rider.' }]);
    h.check(/This packet now has 2 answers\./.test(await page.getByTestId('ai-outcome').innerText()), 'it says the packet has two answers');
    await page.getByTestId('ai-compare-open').click();
    const rows = page.getByTestId('ai-compare-row');
    await rows.first().waitFor();
    h.equal(await rows.count(), 2, 'one row for each code on each passage, whatever words were quoted');
    const first = await rows.first().innerText();
    h.check(!/Model A|Model B|models/.test(first), `a row that waits does not say which models suggested it: ${first.replace(/\s+/g, ' ')}`);
    h.equal(await rows.first().getByTestId('ai-wording').count(), 2, 'the two wordings are there to choose between');
    h.equal(await page.getByTestId('ai-compare-pairs').count(), 0, 'and agreement is not shown');
    await page.screenshot({ path: `${ctx.shots}/ai-compare.png`, fullPage: true });
    await axe('Compare answers, waiting');
    await page.locator('label').filter({ has: page.getByTestId('ai-show-agreement') }).or(page.getByTestId('ai-show-agreement')).first().click();
    await page.getByTestId('ai-compare-pairs').waitFor();
    h.check(/Suggested by 2 of 2 models/.test(await rows.first().innerText()), 'the switch shows how many models suggested each');
    h.check(/50% of 2/.test(await page.getByTestId('ai-compare-pairs').innerText()), 'and how the two compare');
    await axe('Compare answers, with agreement shown');
    await page.getByTestId('ai-show-agreement').click();
    await rows.first().getByTestId('ai-compare-accept').nth(1).click();
    await page.getByTestId('ai-compare-result').waitFor();
    const source = await sourceNamed('ai-riders');
    const made = await rpc('coding.list', { source_id: source.id });
    h.equal(made.map((c) => RIDERS.slice(c.start, c.end)), ['high for me'], 'the wording that was chosen is coded, and only that one');
    await until(async () => (await rows.count()) === 1, 'the decided row to leave the list');
    await until(async () => page.evaluate(() => !!document.activeElement?.closest('[data-compare-row]')), 'the focus to go to the next row');
    await page.getByTestId('ai-compare-undo').click();
    await until(async () => (await rows.count()) === 2, 'the row to wait again');
    await until(async () => page.evaluate(() => !!document.activeElement?.closest('[data-compare-row]')), 'the focus to go back to the row after Undo');
    h.equal((await rpc('coding.list', { source_id: source.id })).length, 0, 'one undo takes the whole decision back');
  });

  await S('a model gives a second look at codings already made, and only the person changes them', async () => {
    const source = await sourceNamed('ai-riders');
    const cost = await codeNamed('AI cost');
    const place = (words) => ({ source_id: source.id, start: RIDERS.indexOf(words), end: RIDERS.indexOf(words) + words.length, code_id: cost.id });
    await rpc('coding.apply', place('too high'));
    await rpc('coding.apply', place('The stop is far'));
    await open('review');
    await radio('Documents I choose').click();
    await pick(/^Documents to send:/, 'Documents to send', 'ai-riders');
    await page.getByTestId('ai-review-build').click();
    await page.getByTestId('ai-review-packet-text').waitFor();
    const text = await page.getByTestId('ai-review-packet-text').inputValue();
    h.check(text.includes('[C1] Code: AI cost\n  Coded words: too high\n  The passage they are in: Fares are too high for me.'), 'the packet holds the coding, its code and the passage round it');
    await page.getByLabel('Which model gave this answer').fill('Model A');
    await page.getByLabel(/^The model.s answer$/).fill('[{"item":"C1","judgment":"match","reason":"Price."},{"item":"C2","judgment":"mismatch","reason":"Distance, not money."}]');
    await page.getByTestId('ai-review-send').click();
    const rows = page.getByTestId('ai-review-row');
    await rows.first().waitFor();
    h.equal(await rows.count(), 1, 'the coding a model doubted is listed, and the match is not');
    h.check(/Model A: Mismatch\./.test(await rows.first().innerText()), 'with the judgment and who gave it');
    h.equal((await rpc('coding.list', { source_id: source.id })).length, 2, 'and no coding was changed');
    await page.screenshot({ path: `${ctx.shots}/ai-review.png`, fullPage: true });
    await axe('Check my coding, with judgments');
    await rows.first().getByTestId('ai-review-keep').click();
    await page.getByTestId('ai-review-none').waitFor();
    await until(async () => (await page.evaluate(() => document.activeElement?.id)) === 'h-ai-review-results', 'the focus to go to the heading when no row is left');
    await page.getByLabel('Show', { exact: true }).selectOption('all');
    h.equal(await rows.count(), 2, 'every coding can be listed');
    h.check(/You kept it/.test(await rows.first().innerText()), 'the one that was kept says so');
    await rows.first().getByTestId('ai-review-remove').click();
    await until(async () => /Removed/.test(await rows.first().getByTestId('ai-review-state').innerText().catch(() => '')), 'the removal to show');
    h.equal((await rpc('coding.list', { source_id: source.id })).map((c) => RIDERS.slice(c.start, c.end)), ['too high'], 'removing takes away that coding and no other');
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    h.check(/2 of 2 codings judged/.test(await page.getByTestId('ai-run').first().innerText()), 'the log tells the second look in a line of its own');
    await rpc('coding.remove', { id: (await rpc('coding.list', { source_id: source.id }))[0].id });
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });

  await S('a model summarizes a code, and only points whose quotations are found come back', async () => {
    const source = await sourceNamed('ai-riders');
    const cost = await codeNamed('AI cost');
    const made = [];
    for (const words of ['Fares are too high for me.', 'The stop is far from my house.']) {
      made.push((await rpc('coding.apply', { source_id: source.id, start: RIDERS.indexOf(words), end: RIDERS.indexOf(words) + words.length, code_id: cost.id })).id);
    }
    const before = await rpc('coding.list', { source_id: source.id });
    await page.reload();
    const back = page.getByRole('button', { name: 'Back to the coding workspace' }).first();
    if (await back.isVisible()) await back.click();
    await codeRow('AI cost').first().click();
    await page.getByRole('button', { name: 'More code actions' }).click();
    await page.getByRole('menuitem', { name: 'Summarize with a model…' }).click();
    await page.getByTestId('ai-summary-tab').waitFor();
    h.equal(await page.getByTestId('ai-summary-code').inputValue(), String(cost.id), 'the tab opens with the code chosen');
    await page.getByTestId('ai-summary-build').click();
    await page.getByTestId('ai-summary-packet-text').waitFor();
    const text = await page.getByTestId('ai-summary-packet-text').inputValue();
    h.check(text.includes('[P1] Fares are too high for me.\n[P2] The stop is far from my house.'), 'the packet holds the passages coded with the code');
    h.check(!text.includes('ai-riders'), 'and not the name of their document');
    await page.getByLabel('Which model gave this answer').fill('Model S');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { point: 'Riders find the fare too dear.', quotes: [{ passage: 'P1', quote: 'Fares are too high' }] },
      { point: 'Stops are badly placed.', quotes: [{ passage: 'P2', quote: 'far from my house' }, { passage: 'P2', quote: 'next to the river' }] },
      { point: 'Riders want free buses.', quotes: [{ passage: 'P1', quote: 'buses should be free' }] },
    ]));
    await page.getByTestId('ai-summary-send').click();
    await page.getByTestId('ai-summary-outcome').waitFor();
    h.check(/2 points were kept, with 2 quotations found word for word/.test(await page.getByTestId('ai-summary-outcome').innerText()), 'two points are kept and the made-up one is not');
    const points = page.getByTestId('ai-summary-point');
    await until(async () => (await points.count()) === 2, 'the two points to show');
    h.check(!/free buses/.test(await page.getByTestId('ai-summary-results').innerText()), 'a point with no quotation found is not shown');
    h.check(/3 things the check refused/.test(await page.getByTestId('ai-summary-answer').innerText()), 'what was refused can be read');
    h.equal(JSON.stringify(await rpc('coding.list', { source_id: source.id })), JSON.stringify(before), 'a summary changes no coding');
    await page.screenshot({ path: `${ctx.shots}/ai-summary.png`, fullPage: true });
    await axe('Summarize a code, with a summary');
    await points.nth(1).getByRole('button', { name: 'Open ai-riders at: far from my house' }).click();
    await until(async () => (await page.evaluate(() => window.getSelection()?.toString() ?? '')) === 'far from my house', 'the quotation to open selected at its place');
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    h.check(/A summary of 2 passages in 2 points/.test(await page.getByTestId('ai-run').first().innerText()), 'the log tells the summary in a line of its own');
    for (const id of made) await rpc('coding.remove', { id });
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });
  await S('a search is summarized across two groups, and a point is kept only when each group it names is quoted', async () => {
    const docs = { 'ai-young': 'The tramfare is too high for students.\n\nWe ride to school.\n', 'ai-old': 'The tramfare is fine with my pass.\n\nThe stop needs a bench.\n' };
    for (const [file, text] of Object.entries(docs)) {
      fs.writeFileSync(path.join(workDir, `${file}.txt`), text, 'utf8');
      await rpc('import.run', { path: path.join(workDir, `${file}.txt`) });
    }
    await rpc('variable.define', { name: 'AI age', level: 'nominal' });
    const changes = [];
    for (const [doc, age] of [['ai-young', 'Under 30'], ['ai-old', 'Over 60']]) {
      const made = await rpc('case.add', { name: `${doc} rider` });
      await rpc('case.assign', { case_id: made.id, source_id: (await sourceNamed(doc)).id });
      changes.push({ case_id: made.id, value: age });
    }
    await rpc('variable.set_values', { variable: 'AI age', changes });
    await page.reload();
    await open('summary');
    await page.getByTestId('ai-summary-basis').locator('label').filter({ hasText: 'What a search finds' }).click();
    await page.getByTestId('ai-summary-search').fill('tramfare');
    await page.getByTestId('ai-summary-compare').selectOption({ label: 'By AI age (Over 60, Under 30)' });
    await page.getByTestId('ai-summary-build').click();
    await page.getByTestId('ai-summary-packet-text').waitFor();
    const text = await page.getByTestId('ai-summary-packet-text').inputValue();
    h.check(text.includes('GROUPS\nA: AI age is Over 60\nB: AI age is Under 30\n'), 'the packet names the groups');
    h.check(text.includes('PASSAGES OF GROUP A (AI age is Over 60)\n[P1] The tramfare is fine with my pass.\n'), 'and sends each passage under its group');
    h.check(!text.includes('bench') && !text.includes('school'), 'only the paragraphs the search found are sent');
    h.check(/compared across 2 groups by AI age: A, Over 60 \(1 passage\); B, Under 30 \(1 passage\)/.test(await page.getByTestId('ai-summary-facts').innerText()), 'the packet tells the groups');
    await page.getByLabel('Which model gave this answer').fill('Model G');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { point: 'The young find the fare too high; the old do not.', groups: ['A', 'B'], quotes: [{ passage: 'P1', quote: 'fine with my pass' }, { passage: 'P2', quote: 'too high for students' }] },
      { point: 'The old want it cheaper.', groups: ['A'], quotes: [{ passage: 'P2', quote: 'too high for students' }] },
    ]));
    await page.getByTestId('ai-summary-send').click();
    await page.getByTestId('ai-summary-outcome').waitFor();
    h.check(/1 point was kept/.test(await page.getByTestId('ai-summary-outcome').innerText()), 'the point quoted outside its group is not kept');
    await page.getByTestId('ai-summary-groups').waitFor();
    h.check(/Group A\s*AI age is Over 60, 1 passage/.test(await page.getByTestId('ai-summary-groups').innerText()), 'the summary lists the groups');
    h.check(/From 2 passages found by the search, built/.test(await page.getByTestId('ai-summary-results').innerText()), 'and says where its passages came from');
    const point = page.getByTestId('ai-summary-point');
    await until(async () => (await point.count()) === 1, 'the one point to show');
    h.check(/Groups A, B/.test(await point.first().innerText()) && /ai-old, group A/.test(await point.first().innerText()), 'the point names its groups and each quotation its group');
    await page.getByTestId('ai-summary-results').screenshot({ path: `${ctx.shots}/ai-summary-groups.png` });
    await axe('Summarize, compared across groups');
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });
  await S('a model checks the codebook, and a finding changes no code', async () => {
    // An earlier step took AI access out of every packet; a check needs two codes to compare.
    await rpc('code.update', { id: (await codeNamed('AI access')).id, ai_suggestible: true });
    const before = JSON.stringify((await rpc('code.list')).map((c) => [c.id, c.version]));
    await page.reload();
    const back = page.getByRole('button', { name: 'Back to the coding workspace' }).first();
    if (await back.isVisible()) await back.click();
    await codeRow('AI cost').first().click();
    await page.getByRole('button', { name: 'More code actions' }).click();
    await page.getByRole('menuitem', { name: 'Check the codebook with a model…' }).click();
    await page.getByTestId('ai-codebook-tab').waitFor();
    h.equal(await page.getByTestId('ai-codebook-branch').inputValue(), '', 'a code with nothing under it opens the check of the whole codebook');
    await page.getByTestId('ai-codebook-gaps').waitFor();
    h.check(/AI access has no definition/.test(await page.getByTestId('ai-codebook-gaps').innerText()), 'what rules find without a model is shown first');
    await page.getByTestId('ai-codebook-tab').locator('.ac-card').first().screenshot({ path: `${ctx.shots}/ai-codebook-setup.png` });
    await page.getByTestId('ai-codebook-build').click();
    await page.getByTestId('ai-codebook-packet-text').waitFor();
    const text = await page.getByTestId('ai-codebook-packet-text').inputValue();
    const label = (name) => (text.match(new RegExp(`\\[(C\\d+)\\] ${name}\\n`)) ?? [])[1];
    const [cost, access] = [label('AI cost'), label('AI access')];
    h.check(cost !== undefined && access !== undefined, 'the packet names each code with a label');
    h.check(text.includes(`[${cost}] AI cost\n  Definition: Talk about money.\n  Use it when: prices or fares come up\n`), 'and says what the codebook says about it');
    h.check(!text.includes('Fares are too high'), 'no word of a document is sent without the tick');
    h.check(/It holds no passage of any document/.test(await page.getByTestId('ai-codebook-facts').innerText()), 'the packet says so');
    await page.getByLabel('Which model gave this answer').fill('Model K');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { codes: [cost, access], problem: 'overlap', why: 'A far stop costs riders money too.', suggestion: 'Say in AI access that cost belongs to AI cost.' },
      { codes: [access], problem: 'thin', why: 'There is nothing to go on.' },
      { codes: ['C999'], problem: 'unclear', why: 'Not there.' },
    ]));
    await page.getByTestId('ai-codebook-send').click();
    await page.getByTestId('ai-codebook-outcome').waitFor();
    h.check(/1 finding was kept/.test(await page.getByTestId('ai-codebook-outcome').innerText()), 'the one finding that passes is kept');
    const findings = page.getByTestId('ai-codebook-finding');
    await until(async () => (await findings.count()) === 1, 'the finding to show');
    const shown = await findings.first().innerText();
    h.check(/Codes that overlap/.test(shown) && /AI cost, AI access/.test(shown), 'the finding names its problem and its codes');
    h.check(/Now: Talk about money/.test(shown) && /Now: no definition/.test(shown), 'beside what each code says now');
    h.check(/Say in AI access that cost belongs to AI cost/.test(shown) && /Nothing is put in for you/.test(shown), 'the suggested wording is shown and not put in');
    h.check(/2 findings the check refused/.test(await page.getByTestId('ai-codebook-answer').innerText()), 'what was refused can be read');
    h.equal(JSON.stringify((await rpc('code.list')).map((c) => [c.id, c.version])), before, 'a check changes no code');
    await page.screenshot({ path: `${ctx.shots}/ai-codebook.png`, fullPage: true });
    await page.getByTestId('ai-codebook-results').screenshot({ path: `${ctx.shots}/ai-codebook-findings.png` });
    await axe('Check the codebook, with a finding');
    await findings.first().getByTestId('ai-codebook-aside').click();
    await until(async () => /1 finding set aside/.test(await page.getByTestId('ai-codebook-answer').innerText()), 'the finding to be set aside');
    await page.getByText('1 finding set aside').click();
    await findings.first().getByRole('button', { name: 'Open the code AI access' }).click();
    await page.getByRole('heading', { level: 2, name: 'Codebook Editor' }).waitFor();
    h.check(true, 'Open the code goes to the code in the Codebook Editor');
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    h.check(/1 finding about \d+ codes, 2 refused by the check/.test(await page.getByTestId('ai-run').first().innerText()), 'the log tells the check in a line of its own');
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });
  await S('a model proposes narrower codes for a broad one, and only the ones made with the passages ticked change the codebook', async () => {
    const text = TRIPS.join('\n\n') + '\n';
    fs.writeFileSync(path.join(workDir, 'ai-trips.txt'), text, 'utf8');
    await rpc('import.run', { path: path.join(workDir, 'ai-trips.txt') });
    const source = await sourceNamed('ai-trips');
    const trips = await rpc('code.add', { name: 'AI trips', definition: 'Anything about getting about.' });
    const tripsId = typeof trips === 'number' ? trips : trips.id;
    for (const words of TRIPS) await rpc('coding.apply', { source_id: source.id, start: text.indexOf(words), end: text.indexOf(words) + words.length, code_id: tripsId });
    const codesBefore = (await rpc('code.list')).length;
    await page.reload();
    const back = page.getByRole('button', { name: 'Back to the coding workspace' }).first();
    if (await back.isVisible()) await back.click();
    await codeRow('AI trips').first().click();
    await page.getByRole('button', { name: 'More code actions' }).click();
    await page.getByRole('menuitem', { name: 'Split into narrower codes with a model…' }).click();
    await page.getByTestId('ai-split-tab').waitFor();
    h.equal(await page.getByTestId('ai-split-code').inputValue(), String(tripsId), 'the tab opens with the code chosen');
    await page.getByTestId('ai-split-build').click();
    await page.getByTestId('ai-split-packet-text').waitFor();
    const packet = await page.getByTestId('ai-split-packet-text').inputValue();
    h.check(packet.includes('[P1] "The fare went up again."') && packet.includes('[P6] "The timetable is wrong."'), 'the packet holds every passage coded with the code');
    h.check(!packet.includes('ai-trips'), 'and not the name of their document');
    await page.getByLabel('Which model gave this answer').fill('Model T');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { name: 'Cost', definition: 'What riders pay.', passages: ['P1', 'P2', 'P3'] },
      { name: 'Delays', definition: 'Buses that come late.', passages: ['P4', 'P5', 'P1'] },
      { name: 'AI trips', definition: 'The same again.', passages: ['P6'] },
    ]));
    await page.getByTestId('ai-split-send').click();
    await page.getByTestId('ai-split-outcome').waitFor();
    h.check(/2 narrower codes were kept\. Nothing in the codebook was changed/.test(await page.getByTestId('ai-split-outcome').innerText()), 'two narrower codes are kept, and nothing is made yet');
    h.equal((await rpc('code.list')).length, codesBefore, 'an answer makes no code');
    const proposals = page.getByTestId('ai-split-proposal');
    await until(async () => (await proposals.count()) === 2, 'the two proposals to show');
    h.check(/2 things the check refused/.test(await page.getByTestId('ai-split-answer').innerText()), 'what was refused can be read');
    h.check(/1 passage no proposal takes; it stays with AI trips/.test(await page.getByTestId('ai-split-left').innerText()), 'the passage no proposal takes is told apart');
    await page.screenshot({ path: `${ctx.shots}/ai-split.png`, fullPage: true });
    await axe('Split a code, with two proposals');

    // The person renames Cost, leaves the third passage with the broad code, and makes it.
    const cost = proposals.first();
    await cost.getByTestId('ai-split-name').fill('AI fares');
    await cost.locator('label').filter({ has: page.getByRole('checkbox', { name: /^Move P3:/ }) }).click();
    h.equal((await cost.getByTestId('ai-split-make').innerText()).trim(), 'Make AI fares and move 2 passages', 'the button says what it will do');
    await cost.getByTestId('ai-split-make').click();
    await until(async () => (await page.getByTestId('ai-split-made').count()) === 1, 'the made code to show');
    const fares = (await rpc('code.list')).find((c) => c.name === 'AI fares');
    h.check(fares !== undefined && fares.parent_id === tripsId && fares.definition === 'What riders pay.', 'the narrower code is made under the broad one, with its definition');
    const now = await rpc('coding.list', { source_id: source.id });
    h.equal(now.filter((c) => c.code_id === fares.id).map((c) => text.slice(c.start, c.end)), TRIPS.slice(0, 2), 'the two ticked passages moved to it');
    h.equal(now.filter((c) => c.code_id === tripsId).length, 4, 'the rest keep the broad code');
    await until(async () => /Made as AI fares under AI trips/.test(await proposals.first().innerText()), 'the proposal to say it was made, by the name it was given');
    h.equal(await proposals.nth(1).getByTestId('ai-split-tick').count(), 2, 'the other proposal can still be made');
    await page.getByTestId('ai-split-results').screenshot({ path: `${ctx.shots}/ai-split-made.png` });

    h.equal((await rpc('undo.next')).next, 'Took back the split: removed the sub-code and moved 2 codings back', 'one Undo takes the split back');
    await rpc('undo');
    h.equal((await rpc('code.list')).length, codesBefore, 'the narrower code is gone');
    h.equal((await rpc('coding.list', { source_id: source.id })).filter((c) => c.code_id === tripsId).length, 6, 'and every passage has the broad code again');
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    h.check(/2 narrower codes proposed from 6 passages, 2 refused by the check/.test(await page.getByTestId('ai-run').first().innerText()), 'the log tells the split in a line of its own');
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });

  await S('two models propose codes from the same passages, and a code is made only when the person chooses it', async () => {
    const lines = ['The fare is more than I can pay.', 'My pass costs half my wages.', 'The bus came late again today.', 'I stood in the rain for an hour.', 'The driver helped me with my pram.', 'There is never a seat in the morning.'];
    fs.writeFileSync(path.join(workDir, 'ai-propose.txt'), lines.join('\n\n') + '\n', 'utf8');
    await rpc('import.run', { path: path.join(workDir, 'ai-propose.txt') });
    await page.reload();
    await open('propose');
    await page.getByTestId('ai-propose-tab').waitFor();
    await radio('Documents I choose').click();
    await pick(/^Documents to send:/, 'Documents to send', 'ai-propose');
    await page.getByTestId('ai-propose-build').click();
    await page.getByTestId('ai-propose-packet-text').waitFor();
    const packet = await page.getByTestId('ai-propose-packet-text').inputValue();
    h.check(packet.includes('[P1] "The fare is more than I can pay."') && packet.includes('[P6] "There is never a seat in the morning."'), 'the packet holds the passages of the chosen document');
    h.check(packet.includes('CODES THE CODEBOOK HAS ALREADY') && !packet.includes('ai-propose'), 'and the names of the codes there are, but not the name of the document');
    h.check(/^The packet has 6 passages and the names of \d+ codes you have already/.test((await page.getByTestId('ai-propose-facts').innerText()).trim()), 'it says what it holds');
    const codesBefore = (await rpc('code.list')).length;
    await page.getByLabel('Which model gave this answer').fill('Model P');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { name: 'Cost of travel', definition: 'What riding costs a person.', quotes: [{ passage: 'P1', quote: 'more than I can pay' }, { passage: 'P2', quote: 'costs half my wages' }] },
      { name: 'Kind drivers', definition: 'Staff who help.', quotes: [{ passage: 'P5', quote: 'helped me with the buggy' }] },
    ]));
    await page.getByTestId('ai-propose-send').click();
    await page.getByTestId('ai-propose-outcome').waitFor();
    h.check(/1 code was kept, with 2 quotations found word for word/.test(await page.getByTestId('ai-propose-outcome').innerText()), 'a code whose only quotation is not in its passage is refused');
    await page.getByTestId('ai-propose-another').click();
    await page.getByLabel('Which model gave this answer').fill('Model Q');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { name: 'costs of travel', definition: 'Money.', quotes: [{ passage: 'P2', quote: 'half my wages' }] },
      { name: 'Crowding', definition: 'No room on the bus.', quotes: [{ passage: 'P6', quote: 'never a seat in the morning' }] },
    ]));
    await page.getByTestId('ai-propose-send').click();
    await until(async () => /This packet now has 2 answers/.test(await page.getByTestId('ai-propose-outcome').innerText()), 'the second answer to be checked');
    h.equal((await rpc('code.list')).length, codesBefore, 'no answer makes a code');
    const answers = page.getByTestId('ai-propose-answer');
    await until(async () => (await answers.count()) === 2, 'both answers to show');
    h.check(/Also proposed by Model Q as costs of travel/.test(await answers.first().innerText()), 'names that read alike are shown together');
    await page.getByTestId('ai-propose-results').screenshot({ path: `${ctx.shots}/ai-propose.png` });
    await axe('Propose codes, with two answers');

    const crowding = answers.nth(1).getByTestId('ai-propose-code').nth(1);
    await crowding.getByTestId('ai-propose-choose').click();
    await crowding.getByTestId('ai-propose-name').fill('AI crowding');
    await crowding.getByTestId('ai-propose-make').click();
    await until(async () => (await crowding.getByTestId('ai-propose-made').count()) === 1, 'the made code to show');
    const made = await codeNamed('AI crowding');
    h.check(made !== undefined && made.definition === 'No room on the bus.' && made.parent_id === null, 'the code is made at the top level, with its definition');
    h.equal((await rpc('coding.list', { source_id: (await sourceNamed('ai-propose')).id })).length, 0, 'and with no codings');
    h.check(/Made as AI crowding/.test(await crowding.innerText()), 'the proposal says it was made, by the name it was given');
    await rpc('undo');
    h.equal(await codeNamed('AI crowding'), undefined, 'one Undo takes the code back');
    await open('log');
    await page.getByTestId('ai-run').first().waitFor();
    h.check(/1 code proposed from 6 passages|2 codes proposed from 6 passages/.test(await page.getByTestId('ai-run').first().innerText()), 'the log tells the packet in a line of its own');
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });

  await S('a whole document goes in order, in parts, and each part\'s answer is checked like any packet\'s', async () => {
    const paras = Array.from({ length: 30 }, (_, i) => `Paragraph ${i + 1} says the fares went up again. ${'The bus was late and full. '.repeat(14)}`);
    fs.writeFileSync(path.join(workDir, 'ai-whole.txt'), paras.join('\n\n') + '\n', 'utf8');
    await rpc('import.run', { path: path.join(workDir, 'ai-whole.txt') });
    const src = await sourceNamed('ai-whole');
    await rpc('coding.apply', { source_id: src.id, start: 0, end: 11, code_id: (await codeNamed('AI cost')).id });
    await page.reload();
    await open('packet');
    await page.getByTestId('ai-packet-tab').waitFor();
    await radio('One whole document, in order').click();
    await page.getByTestId('ai-document').selectOption({ label: 'ai-whole' });
    await page.getByTestId('ai-part').fill('5000');
    await page.getByTestId('ai-build').click();
    await page.getByTestId('ai-packet-text').waitFor();
    const facts = await page.getByTestId('ai-packet-facts').innerText();
    const parts = Number((/part 1 of (\d+) of ai-whole, in order/.exec(facts) ?? [])[1]);
    h.check(parts >= 3, `the document is sent in parts (${facts.split('\n')[0]})`);
    const first = await page.getByTestId('ai-packet-text').inputValue();
    h.check(first.includes('Read all of it first') && first.includes('DOCUMENT\n[P1] Paragraph 1 says'), 'the packet asks the model to read it all, and starts at the first passage, coded or not');
    h.check(!first.includes('ai-whole'), 'the name of the document is not sent');
    await page.getByTestId('ai-next').click();
    await until(async () => /part 2 of/.test(await page.getByTestId('ai-packet-facts').innerText()), 'the second part to be built');
    const second = await page.getByTestId('ai-packet-text').inputValue();
    const found = /\[(P\d+)\] Paragraph (\d+) says/.exec(second) ?? [];
    h.check(second.includes('DOCUMENT\n[P1] ') && Number(found[2]) > 1 && !second.includes('Paragraph 1 says'), 'the second part goes on from where the first ended, its labels from P1');
    const other = found[1] === 'P1' ? 'P2' : 'P1';
    await page.getByLabel('Which model gave this answer').fill('Model W');
    await page.getByLabel(/^The model.s answer$/).fill(JSON.stringify([
      { passage: found[1], code: 'AI cost', quote: 'the fares went up again', reason: 'fares' },
      { passage: other, code: 'AI cost', quote: 'the fares came down', reason: 'made up' },
    ]));
    await page.getByTestId('ai-send').click();
    await page.getByTestId('ai-outcome').waitFor();
    const said = await page.getByTestId('ai-outcome').innerText();
    h.check(/1 suggestion passed the check/.test(said), `one suggestion passes and one is refused (${said.split('\n')[0]})`);
    h.equal(await page.getByTestId('ai-refused').locator('li').count(), 1, 'the made-up quotation is refused');
    await page.getByTestId('ai-packet-tab').screenshot({ path: `${ctx.shots}/ai-whole-document.png` });
    await axe('Prompt packet, a part of a whole document');
    await radio('Passages, one by one').click();
    await page.getByRole('tab', { name: 'Home', exact: true }).click();
  });
}
