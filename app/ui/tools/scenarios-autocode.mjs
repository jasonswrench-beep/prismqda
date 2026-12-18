// Auto Code: finding passages by words, by speaker, and by heading; previewing without changing anything; the review queue
// (accept, reject, adjust, accept a whole run, one undo for a whole decision); and what each step leaves in the engine. The
// documents are the check's own, so nothing here depends on what earlier steps left in the project.

import fs from 'node:fs';
import path from 'node:path';

const WORDS = 'The cost was high. We stayed anyway.\n\nAccess was easy and the staff were warm. No problem at all.\n\nThe cost of access is a worry. It keeps coming up.\n';
const TALK = 'Interviewer: How do you get to work?\nPriya: I take the train most days.\nINTERVIEWER: And the cost?\npriya: It costs a lot.\nSam: I walk.\n';
const LIKE = [
  'The bus fare is more than we can afford each week.',
  'The ticket price went up and the fare is expensive now.',
  'Money is short, and an expensive ticket means we stay home.',
  'A cheaper fare would help; the ticket price is hard to afford.',
  'We pay too much money for the monthly pass and the fare.',
  'I cannot afford the train fare, the price is too high for me.',
  'The garden by the river is lovely in spring.',
  'Our choir sings in the old church on Sundays.',
].join('\n\n') + '\n';
const REPORT = '# Background\n\nPeople ride the bus.\n\n# Findings\n\nThe cost is high.\n\n## Access\n\nStops are far apart.\n\n# Next steps\n\nAsk again.\n';

export async function runAutoCode(ctx, api) {
  const { h, rpc, workDir } = ctx;
  const { page, S, axe, waitStatus, codeRow, openCodingOptions } = api;

  const sourceNamed = async (name) => (await rpc('source.list')).find((s) => s.name === name);
  const codeNamed = async (name) => (await rpc('code.list')).find((c) => c.name === name);
  const textOf = async (sourceId, start, end) => Array.from((await rpc('source.get', { id: sourceId })).text).slice(start, end).join('');
  const queueTab = () => page.getByRole('tablist', { name: 'Auto Code' }).getByRole('tab', { name: /^Review queue/ });
  const setupTab = () => page.getByRole('tablist', { name: 'Auto Code' }).getByRole('tab', { name: 'Set up' });
  const rows = () => page.getByTestId('ac-row');
  const radio = (label) => page.locator('label').filter({ hasText: label });

  /** Opens the page from the ribbon, on a half. */
  async function open(half) {
    if (!(await page.getByRole('heading', { level: 2, name: 'Auto Code' }).isVisible())) {
      await page.getByRole('tab', { name: 'Home', exact: true }).click();
      await page.getByRole('button', { name: 'Auto Code', exact: true }).click();
      await page.getByRole('heading', { level: 2, name: 'Auto Code' }).waitFor();
    }
    await (half === 'queue' ? queueTab() : setupTab()).click();
  }

  /** Picks the documents the form looks in. */
  async function lookIn(...names) {
    await radio('Documents I choose').click();
    await page.getByRole('button', { name: /^Documents to look in:/ }).click();
    const dialog = page.getByRole('dialog', { name: 'Documents to look in' });
    await dialog.waitFor();
    await dialog.getByRole('button', { name: 'None' }).click();
    for (const n of names) await dialog.locator('label').filter({ has: page.getByRole('checkbox', { name: n, exact: true }) }).click();
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
  }

  const facts = async () => (await page.getByTestId('ac-facts').locator('li').allTextContents()).map((t) => t.trim());
  const found = async () => {
    // What was found before is still on the page until the new answer replaces it, so wait for its "earlier version" mark to go.
    const stale = page.getByTestId('ac-stale');
    const wasStale = await stale.isVisible();
    await page.getByTestId('ac-find').click();
    if (wasStale) await stale.waitFor({ state: 'hidden' });
    await page.getByTestId('ac-facts').waitFor();
    return facts();
  };

  await S('Auto Code opens from the ribbon, says no AI is used, and asks for what is missing', async () => {
    for (const [file, text] of [['ac-words.txt', WORDS], ['ac-talk.txt', TALK], ['ac-report.md', REPORT]]) fs.writeFileSync(path.join(workDir, file), text, 'utf8');
    await rpc('import.run', { path: path.join(workDir, 'ac-words.txt') });
    await rpc('import.run', { path: path.join(workDir, 'ac-talk.txt'), source_type: 'transcript', interviewers: ['Interviewer'] });
    await rpc('import.run', { path: path.join(workDir, 'ac-report.md') });
    // The sample has Cost; the check makes what is missing, so it does not depend on the sample's wording and can run alone.
    for (const name of ['Cost', 'Access']) if (!(await codeNamed(name))) await rpc('code.add', { name });
    await page.reload();
    await open('setup');
    const tabs = (await page.getByRole('tablist', { name: 'Auto Code' }).getByRole('tab').allTextContents()).map((t) => t.trim());
    h.equal(tabs, ['Set up', 'Review queue'], 'the two halves; nothing waits yet');
    h.check(/No AI or language model is used/.test(await page.getByRole('main').innerText()), 'it says that no model is involved');
    h.check(/Suggestions that come back from a chatbot wait in this same queue/.test(await page.getByTestId('ac-ai-note').innerText()), 'and that suggestions from a chatbot wait in the same queue, with a way to the AI Assistant');
    await page.getByTestId('ac-find').click();
    const alert = await page.getByRole('main').getByRole('alert').first().innerText();
    h.check(/Type the words to find/.test(alert), `an empty form says what is missing: ${alert}`);
    await axe('Auto Code, set up before anything is typed');
  });

  await S('Find shows what a run would suggest and changes nothing', async () => {
    const cost = await codeNamed('Cost');
    await page.getByLabel('Words to find').fill('cost');
    await lookIn('ac-words');
    await page.getByLabel('Code to suggest', { exact: true }).selectOption(String(cost.id));
    const read = await page.getByTestId('ac-readback').innerText();
    h.check(/Find cost in ac-words, and suggest the code Cost for the whole sentence\./.test(read), `the run is read back in words: ${read.replace(/\s+/g, ' ').slice(0, 160)}`);
    const sentences = await found();
    h.equal(sentences, ['Found 2 places.', '2 suggestions in 1 document can be sent to the review queue.'], 'it says what it found');
    const text = await page.getByTestId('ac-found').innerText();
    h.check(/The cost was high\./.test(text) && /The cost of access is a worry\./.test(text), 'and shows the two sentences');
    h.equal((await rpc('proposal.list')).length, 0, 'nothing is in the queue');
    h.equal((await rpc('coding.list', { source_id: (await sourceNamed('ac-words')).id })).length, 0, 'and nothing is coded');
    await page.screenshot({ path: `${ctx.shots}/autocode-setup.png`, fullPage: true });
    await axe('Auto Code, set up with what a run finds');
  });

  await S('changing the form marks what was found as an earlier version and stops it being sent', async () => {
    await page.getByLabel('Words to find').fill('access');
    await page.getByTestId('ac-stale').waitFor();
    h.equal(await page.getByTestId('ac-send').isDisabled(), true, 'an earlier version cannot be sent');
    await page.getByLabel('Words to find').fill('cost');
    await page.getByTestId('ac-stale').waitFor({ state: 'hidden' });
    h.equal(await page.getByTestId('ac-send').isDisabled(), false, 'putting it back makes it current again');
  });

  await S('sending makes a run in the review queue, and the words are shown in their place', async () => {
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    h.equal(await queueTab().getAttribute('aria-selected'), 'true', 'the page moves to the review queue');
    h.check(/^Review queue \(2\)$/.test((await queueTab().innerText()).trim()), 'and the tab says two wait');
    await page.getByRole('heading', { level: 3, name: 'Words: cost' }).waitFor();
    await rows().first().waitFor();
    h.equal(await rows().count(), 2, 'two suggestions');
    const first = await rows().first().innerText();
    h.check(/The cost was high\./.test(first) && /We stayed anyway\./.test(first), `the first shows the sentence and the words after it: ${first.replace(/\s+/g, ' ').slice(0, 140)}`);
    h.check(/Cost/.test(first) && /ac-words/.test(first) && /autocoded from search: cost/.test(first), 'with its code, its document, and why it was suggested');
    const pending = await rpc('proposal.list', { status: 'pending' });
    h.equal(pending.length, 2, 'the engine has two waiting');
    h.equal((await rpc('coding.list', { source_id: (await sourceNamed('ac-words')).id })).length, 0, 'and still nothing is coded');
    await page.screenshot({ path: `${ctx.shots}/autocode-queue.png`, fullPage: true });
    await axe('Auto Code, the review queue');
  });

  await S('accepting one by keyboard codes it and moves to the next, and Undo takes it back', async () => {
    const words = await sourceNamed('ac-words');
    const accept = rows().first().getByTestId('ac-accept');
    await accept.focus();
    await page.keyboard.press('Enter');
    await page.getByTestId('ac-result').waitFor();
    h.check(/Accepted 1 suggestion; it is now coded\./.test(await page.getByTestId('ac-result').innerText()), 'the result is told');
    await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 1);
    const codings = await rpc('coding.list', { source_id: words.id });
    h.equal(codings.length, 1, 'one coding is made');
    h.equal(await textOf(words.id, codings[0].start, codings[0].end), 'The cost was high.', 'of the first sentence');
    h.check((await page.evaluate(() => document.activeElement?.closest('[data-ac-row]') !== null)), 'the focus is on the next suggestion, not lost');
    h.check(/^Review queue \(1\)$/.test((await queueTab().innerText()).trim()), 'the tab count follows');
    await page.getByTestId('ac-undo').click();
    await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 2);
    h.equal((await rpc('coding.list', { source_id: words.id })).length, 0, 'the coding is gone');
    h.equal((await rpc('proposal.list', { status: 'pending' })).length, 2, 'and both wait again');
  });

  await S('rejecting one keeps it listed as rejected, and the filter and the counts say so', async () => {
    await rows().first().getByTestId('ac-reject').click();
    await page.getByTestId('ac-result').waitFor();
    h.check(/Rejected 1 suggestion\./.test(await page.getByTestId('ac-result').innerText()), 'the result is told');
    await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 1);
    await radio('Rejected (1)').click();
    await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 1 && /Rejected/.test(document.querySelector('[data-ac-row]').textContent));
    h.check(true, 'the Rejected filter lists it, marked as rejected');
    await radio('Waiting (1)').click();
    await page.getByTestId('ac-undo').click();
    await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 2);
    h.equal((await rpc('proposal.list', { status: 'rejected' })).length, 0, 'Undo puts it back in the queue');
  });

  await S('the keyboard keeps its place through every decision in the queue and every Undo', async () => {
    const at = () => page.evaluate(() => ({ row: [...document.querySelectorAll('[data-ac-row]')].indexOf(document.activeElement?.closest('[data-ac-row]')), on: document.activeElement?.id || document.activeElement?.getAttribute('data-testid') || document.activeElement?.tagName }));
    const lands = async (rowCount, row, what) => {
      await page.waitForFunction((n) => document.querySelectorAll('[data-ac-row]').length === n, rowCount);
      const there = await page
        .waitForFunction(([n, i]) => document.querySelectorAll('[data-ac-row]').length === n && (i === null ? document.activeElement?.id === 'h-ac-queue' : document.activeElement?.closest('[data-ac-row]') === document.querySelectorAll('[data-ac-row]')[i] && !document.activeElement.disabled), [rowCount, row], { timeout: 3000 })
        .then(() => true, () => false);
      h.check(there, `${what}: the focus is on ${JSON.stringify(await at())}`);
    };
    const press = async (target) => {
      await target.focus();
      await page.keyboard.press('Enter');
    };
    for (const [button, word] of [['ac-accept', 'accepting'], ['ac-reject', 'rejecting'], ['ac-accept', 'accepting again']]) {
      await press(rows().first().getByTestId(button));
      await lands(1, 0, `${word} the first goes to the one that takes its place`);
      await press(page.getByTestId('ac-undo'));
      await lands(2, 0, 'and Undo goes back to it');
      await press(rows().nth(1).getByTestId(button));
      await lands(1, 0, `${word} the last goes to the one before it`);
      await press(rows().first().getByTestId(button));
      await lands(0, null, `${word} the only one goes to the heading`);
      await press(page.getByTestId('ac-undo'));
      await lands(1, 0, 'Undo goes to the one put back');
      // Its message is gone, so the decision before it is taken back as anywhere.
      await page.keyboard.press('Control+z');
      await page.waitForFunction(() => document.querySelectorAll('[data-ac-row]').length === 2);
    }
    // A decision that could not be made leaves the list as it was, and the focus on it.
    const refuse = (route) => (/"proposal\.decide"/.test(route.request().postData() ?? '') ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ok: false, error: { code: 'invalid', message: 'refused for the check' } }) }) : route.fallback());
    await page.route('**/rpc', refuse);
    await press(rows().nth(1).getByTestId('ac-accept'));
    await waitStatus(/refused for the check/).catch(() => '');
    await lands(2, 1, 'a decision that was refused stays on its suggestion');
    await page.unroute('**/rpc', refuse);
  });

  await S('a suggestion can be adjusted by whole words and given another code before it is accepted', async () => {
    const words = await sourceNamed('ac-words');
    const access = await codeNamed('Access');
    h.check(access !== undefined, 'the sample has a code Access to give');
    const row = rows().nth(1);
    h.check(/The cost of access is a worry\./.test(await row.innerText()), 'the second suggestion is the sentence about the cost of access');
    await row.getByTestId('ac-adjust').click();
    const editor = page.getByTestId('ac-adjust-editor');
    await editor.waitFor();
    await editor.getByRole('button', { name: 'Start one word later' }).click();
    await editor.getByRole('button', { name: 'End one word earlier' }).click();
    h.equal((await editor.getByTestId('ac-adjust-passage').locator('mark').innerText()).trim(), 'cost of access is a', 'the words follow the buttons');
    await editor.getByLabel('Code', { exact: true }).selectOption(String(access.id));
    await axe('Auto Code, adjusting a suggestion');
    await editor.getByTestId('ac-adjust-save').click();
    await editor.waitFor({ state: 'hidden' });
    const changed = (await rpc('proposal.list', { status: 'pending' })).find((p) => p.text === 'cost of access is a');
    h.check(changed !== undefined && changed.code_id === access.id, 'the engine has the new words and the new code');
    h.check(/Access/.test(await rows().nth(1).innerText()), 'and the row shows the new code');
    await rows().nth(1).getByTestId('ac-accept').click();
    await page.getByTestId('ac-result').waitFor();
    const codings = await rpc('coding.list', { source_id: words.id });
    h.equal(codings.length, 1, 'accepting makes one coding');
    h.equal([codings[0].code_id, await textOf(words.id, codings[0].start, codings[0].end)], [access.id, 'cost of access is a'], 'with the adjusted words and code');
  });

  await S('running the same search again says what is already waiting or coded, and sends only what is new', async () => {
    await open('setup');
    await page.getByLabel('Words to find').fill('cost');
    let sentences = await found();
    h.check(sentences.includes('Found 2 places.') && sentences.some((t) => /^1 is already waiting in the review queue/.test(t)) && sentences.some((t) => /^1 suggestion in 1 document/.test(t)), `a waiting suggestion is left out: ${sentences.join(' | ')}`);
    const access = await codeNamed('Access');
    await page.getByLabel('Words to find').fill('access');
    await page.getByLabel('Each suggestion covers').selectOption('hit');
    await page.getByLabel('Code to suggest', { exact: true }).selectOption(String(access.id));
    sentences = await found();
    h.check(sentences.some((t) => /^1 is already coded this way/.test(t)), `the word inside the accepted coding is left out: ${sentences.join(' | ')}`);
    await page.getByLabel('Words to find').fill('nonsenseword');
    sentences = await found();
    h.equal(sentences, ['Nothing was found.', 'There is nothing new to send.'], 'a search that finds nothing says so');
    h.equal(await page.getByTestId('ac-send').isDisabled(), true, 'and there is nothing to send');
  });

  await S('a whole run is accepted in one step and taken back with one undo, and so is rejecting it', async () => {
    const words = await sourceNamed('ac-words');
    const cost = await codeNamed('Cost');
    await page.getByLabel('Words to find').fill('was OR were OR is');
    await page.getByLabel('Code to suggest', { exact: true }).selectOption(String(cost.id));
    const sentences = await found();
    h.check(sentences.includes('Found 4 places.'), `four places: ${sentences.join(' | ')}`);
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByRole('heading', { level: 3, name: /^Words: was OR were OR is/ }).waitFor();
    const before = (await rpc('coding.list', { source_id: words.id })).length;
    await page.getByTestId('ac-accept-all').click();
    await page.getByTestId('ac-result').waitFor();
    h.check(/Accepted 4 suggestions; they are now coded\./.test(await page.getByTestId('ac-result').innerText()), 'the result counts them');
    h.equal((await rpc('coding.list', { source_id: words.id })).length, before + 4, 'four codings are made');
    await page.getByTestId('ac-undo').click();
    const said = await waitStatus(/Took back 4 accepted suggestions/);
    h.check(/Took back 4 accepted suggestions/.test(said), `one undo takes back all four: ${said}`);
    h.equal((await rpc('coding.list', { source_id: words.id })).length, before, 'the codings are gone');
    h.equal((await rpc('proposal.list', { status: 'pending' })).length, 5, 'and the four wait again with the one still waiting');
    await page.getByTestId('ac-reject-all').click();
    await page.getByTestId('ac-result').waitFor();
    h.check(/Rejected 4 suggestions\./.test(await page.getByTestId('ac-result').innerText()), 'rejecting the whole run is one step too');
    await page.getByTestId('ac-undo').click();
    await waitStatus(/Put 4 rejected suggestions back in the queue/);
    h.equal((await rpc('proposal.list', { status: 'pending' })).length, 5, 'and one undo puts the four back');
  });

  await S('speakers are listed once each, a code of their own name is ready, and their turns become suggestions', async () => {
    await open('setup');
    await radio('Speakers').filter({ hasText: /Every turn/ }).click();
    await lookIn('ac-talk');
    const table = page.getByTestId('ac-speakers');
    await table.waitFor();
    const cells = await table.locator('tbody tr').evaluateAll((rs) => rs.map((r) => [...r.querySelectorAll('th,td')].map((c) => c.textContent.replace(/\s+/g, ' ').trim())));
    h.check(/^Interviewer/.test(cells[0][1]) && /Also written: INTERVIEWER/.test(cells[0][1]) && /0 \(2 left out of coding\)/.test(cells[0][2]), `the interviewer's spellings are one speaker and the turns left out are counted: ${cells[0].join(' | ')}`);
    h.check(/^Priya/.test(cells[1][1]) && /Also written: priya/.test(cells[1][1]) && cells[1][2] === '2', `Priya and priya are one speaker with two turns: ${cells[1].join(' | ')}`);
    h.equal(cells[2][2], '1', 'Sam has one turn');
    h.equal(await page.getByRole('checkbox', { name: 'Use the turns of Interviewer' }).isDisabled(), true, 'a speaker with no turns to code cannot be chosen');
    await axe('Auto Code, speakers');
    for (const n of ['Priya', 'Sam']) await page.locator('label').filter({ has: page.getByRole('checkbox', { name: `Use the turns of ${n}` }) }).click();
    const sentences = await found();
    h.equal(sentences, ['Found 3 turns.', '3 suggestions in 1 document can be sent to the review queue.'], 'three turns');
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByRole('heading', { level: 3, name: 'Speakers: Priya, Sam' }).waitFor();
    const priya = await codeNamed('Priya');
    h.check(priya !== undefined && (await codeNamed('Sam')) !== undefined, 'a code for each speaker was made when the run was sent');
    h.check(/^#/.test(priya.color) && priya.color !== '#808080', `with a color from the palette: ${priya.color}`);
    await page.getByTestId('ac-accept-all').click();
    await page.getByTestId('ac-result').waitFor();
    const talk = await sourceNamed('ac-talk');
    const codings = await rpc('coding.list', { source_id: talk.id });
    h.equal(codings.length, 3, 'accepting codes the three turns');
    h.equal(await textOf(talk.id, codings[0].start, codings[0].end), 'I take the train most days.', "Priya's first turn, without her name");
  });

  await S('headings give the sections under them, and documents without headings say so', async () => {
    await open('setup');
    await radio('Headings').filter({ hasText: /section under each heading/ }).click();
    await lookIn('ac-words');
    await page.getByText(/have no headings, so there is nothing to use/).waitFor();
    h.check(true, 'a document without headings says so');
    await lookIn('ac-report');
    const level1 = page.locator('label').filter({ has: page.getByRole('checkbox', { name: /^Level 1/ }) });
    await level1.waitFor();
    h.check(/Level 1 \(3 headings in 1 document\)/.test(await level1.innerText()) && /Level 2 \(1 heading in 1 document\)/.test(await page.getByRole('group', { name: 'Heading levels' }).innerText()), 'the levels the documents have are listed with their counts');
    await level1.click();
    await page.getByLabel('Only headings that contain (optional)').fill('findings');
    await page.getByLabel('Code to suggest', { exact: true }).selectOption('new');
    await page.getByLabel('Name of the new code for Code to suggest').fill('Findings section');
    await axe('Auto Code, headings');
    const sentences = await found();
    h.equal(sentences, ['Found 1 section.', '1 suggestion in 1 document can be sent to the review queue.'], 'one section');
    const example = await page.getByRole('list', { name: 'Examples of what it finds' }).innerText();
    h.check(/Findings/.test(example) && /Stops are far apart\./.test(example), 'it runs through the level-2 heading inside it');
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByTestId('ac-accept-all').click();
    await page.getByTestId('ac-result').waitFor();
    const report = await sourceNamed('ac-report');
    const codings = await rpc('coding.list', { source_id: report.id });
    h.equal(codings.length, 1, 'one coding');
    const coded = await textOf(report.id, codings[0].start, codings[0].end);
    h.check(coded.startsWith('Findings') && coded.endsWith('Stops are far apart.'), `the whole section is coded: ${JSON.stringify(coded)}`);
  });

  await S('the History page tells a bulk decision as one line', async () => {
    const events = await rpc('events.list', { limit: 500 });
    const accepts = events.filter((e) => e.action === 'proposal.accept');
    h.check(accepts.length >= 6, `the engine logs each accepted suggestion (${accepts.length})`);
    // The page folds them: look at the Project overview's recent activity.
    await page.getByRole('button', { name: 'Back to the coding workspace' }).first().click();
    await page.keyboard.press('Control+k');
    const dialog = page.getByRole('dialog', { name: 'Search or run a command' });
    await dialog.waitFor();
    await page.keyboard.type('overview');
    await dialog.getByRole('option', { name: /Go to the project overview/ }).click();
    await page.getByRole('heading', { level: 2 }).first().waitFor();
    const text = await page.getByRole('main').innerText();
    h.check(/Accepted \d+ suggested codings/.test(text) || /Accepted a suggested coding/.test(text), `the overview tells acceptances in one line each: ${text.match(/Accepted[^\n]{0,40}/)?.[0]}`);
    h.check(!/Coded .* as Priya/.test(text), 'and does not list the codings the acceptance made one by one');
    h.check(/suggestions? from Auto Code or an AI (is|are) waiting for your decision/.test(text), 'and, with suggestions still waiting, offers the review as the next step');
    await page.getByRole('button', { name: 'Review the suggestions' }).click();
    await page.getByTestId('autocode-queue').waitFor();
    h.check(true, 'which opens the review queue');
  });

  await S('what a person turned down is not suggested again unless they ask for it', async () => {
    await open('setup');
    const cost = await codeNamed('Cost');
    await radio('Words').filter({ hasText: /Passages that contain/ }).click();
    await lookIn('ac-words');
    await page.getByLabel('Words to find').fill('worry');
    await page.getByLabel('Each suggestion covers').selectOption('hit');
    await page.getByLabel('Code to suggest', { exact: true }).selectOption(String(cost.id));
    await found();
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByTestId('ac-reject-all').click();
    await page.getByTestId('ac-result').waitFor();
    await page.screenshot({ path: `${ctx.shots}/autocode-queue-after.png`, fullPage: true });
    await open('setup');
    let sentences = await found();
    h.check(sentences.some((s) => /rejected|turned down/i.test(s)), `the run says it was turned down before: ${sentences.join(' | ')}`);
    h.equal(await page.getByTestId('ac-send').isDisabled(), true, 'so there is nothing to send');
    await page.getByTestId('ac-again').click();
    sentences = await found();
    h.check(sentences.some((s) => /^[1-9]\d* suggestions? in/.test(s)), `asked for, it is suggested again: ${sentences.join(' | ')}`);
    await page.getByTestId('ac-again').click();
  });

  await S('Find more like this lists the passages that share the coded ones\' words, and sends only the ticked ones', async () => {
    fs.writeFileSync(path.join(workDir, 'ac-like.txt'), LIKE, 'utf8');
    const like = (await rpc('import.run', { path: path.join(workDir, 'ac-like.txt') })).outcome.source_ids[0];
    const fares = (await rpc('code.add', { name: 'Fares' })).id;
    const text = (await rpc('source.get', { id: like })).text;
    for (const para of LIKE.split('\n\n').slice(0, 5)) {
      const start = Array.from(text.slice(0, text.indexOf(para))).length;
      await rpc('coding.apply', { source_id: like, start, end: start + Array.from(para).length, code_id: fares });
    }
    await page.reload();
    // From a code: its menu in the coding workspace.
    const back = page.getByRole('button', { name: 'Back to the coding workspace' }).first();
    if (await back.isVisible()) await back.click();
    await codeRow('Fares').first().click();
    await page.getByRole('button', { name: 'More code actions' }).click();
    await page.getByRole('menuitem', { name: 'Find more like these…' }).click();
    await page.getByRole('heading', { level: 2, name: 'Auto Code' }).waitFor();
    h.equal(await page.getByTestId('ac-like-code').inputValue(), String(fares), 'Auto Code opens on Like coded passages with the code chosen');
    const read = (await page.getByTestId('ac-readback').innerText()).replace(/\s+/g, ' ');
    h.check(/List the passages in every document whose words are most like the passages coded Fares, and suggest Fares for the ones you tick\./.test(read), `the run is read back in words: ${read.slice(0, 200)}`);
    h.check(/the same words, not the same meaning/.test(await page.getByRole('main').innerText()), 'the page says it finds the same words, not the same meaning');
    await lookIn('ac-like');
    await page.getByTestId('ac-find').click();
    await page.getByTestId('ac-like-list').waitFor();
    const sentences = await facts();
    h.check(sentences[0] === 'The list is made from 5 passages coded Fares.' && sentences.includes('3 passages not coded Fares were looked at.'), `it says what the list rests on: ${sentences.join(' | ')}`);
    h.equal(await page.getByTestId('ac-thin').count(), 0, 'five coded passages are not called too few');
    const listed = page.getByTestId('ac-like-row');
    h.equal(await listed.count(), 1, 'only the passage that shares their words is listed');
    const first = (await listed.first().innerText()).replace(/\s+/g, ' ');
    h.check(/I cannot afford the train fare/.test(first) && /shared words: [^|]*fare/.test(first), `with the words that brought it up: ${first.slice(0, 200)}`);
    h.check(!/\d+ ?%|score/i.test(first), 'and no score or percent');
    h.equal(await page.getByTestId('ac-send').isDisabled(), true, 'nothing is sent until a passage is ticked');
    h.equal((await rpc('proposal.list', { status: 'pending' })).filter((p) => p.code_id === fares).length, 0, 'and the list put nothing in the queue');
    await axe('Auto Code, passages like the coded ones');
    await page.screenshot({ path: `${ctx.shots}/autocode-like.png`, fullPage: true });
    await listed.first().locator('label').first().click();
    h.check(/^Send 1 suggestion to the review queue$/.test((await page.getByTestId('ac-send').innerText()).trim()), 'the button counts what is ticked');
    await page.getByTestId('ac-send').click();
    await page.getByTestId('autocode-queue').waitFor();
    await page.getByRole('heading', { level: 3, name: 'Like Fares' }).waitFor();
    const waiting = (await rpc('proposal.list', { status: 'pending' })).filter((p) => p.code_id === fares);
    h.equal(waiting.length, 1, 'one suggestion waits');
    h.check(/^found like Fares: .*fare/.test(waiting[0].rationale) && waiting[0].text === 'I cannot afford the train fare, the price is too high for me.', `for the whole passage, saying why: ${waiting[0].rationale}`);
    h.equal((await rpc('coding.list', { source_id: like })).length, 5, 'and nothing more is coded until it is accepted');
  });

  await S('Find more like this starts from one coded passage, and says when too few passages make the list', async () => {
    await page.getByRole('button', { name: 'Back to the coding workspace' }).first().click();
    const fares = await codeNamed('Fares');
    const like = await sourceNamed('ac-like');
    const coding = (await rpc('coding.list', { source_id: like.id })).find((c) => c.code_id === fares.id);
    await codeRow('Fares').first().click();
    await page.getByRole('button', { name: 'More code actions' }).click();
    await page.getByRole('menuitemcheckbox', { name: 'Show passages of this code' }).click();
    const row = page.getByRole('grid', { name: 'Retrieved Segments' }).getByRole('row').filter({ hasText: 'The bus fare' });
    await row.first().click();
    await page.getByTestId('coding-detail').waitFor();
    await openCodingOptions();
    await page.getByTestId('detail-more-like').click();
    await page.getByTestId('ac-like-one').waitFor();
    h.check(/Starting from one passage coded Fares: “The bus fare is more than we can afford each week\.”/.test(await page.getByTestId('ac-like-one').innerText()), 'the passage to start from is shown');
    h.check(/most like one passage coded Fares/.test(await page.getByTestId('ac-readback').innerText()), 'and read back');
    await page.getByTestId('ac-find').click();
    await page.getByTestId('ac-thin').waitFor();
    h.check(/Only 1 coded passage made this list/.test(await page.getByTestId('ac-thin').innerText()), 'one passage is called too few');
    h.check((await facts()).some((f) => /^1 is already waiting in the review queue/.test(f)), 'and the one waiting from before is left out');
    await axe('Auto Code, passages like one coded passage');
    await page.getByTestId('ac-like-all').click();
    await page.getByTestId('ac-like-one').waitFor({ state: 'hidden' });
    await page.getByTestId('ac-stale').waitFor();
    h.check(true, 'going back to every passage of the code marks the list as an earlier one');
    h.check(coding !== undefined, 'the passage started from is a coding of Fares');
  });

  await S('related words are offered beside the words to find, and only the ticked ones are added', async () => {
    await open('setup');
    await radio('Passages that contain words').click();
    await lookIn('ac-like');
    await page.getByLabel('Words to find').fill('fare');
    const waiting = (await rpc('proposal.list', { status: 'pending' })).length;
    await page.getByTestId('ac-related-find').click();
    await page.getByTestId('ac-related-found').waitFor();
    const head = (await page.getByTestId('ac-related-term').first().innerText()).replace(/\s+/g, ' ');
    h.check(/^fare, in 5 passages/.test(head), `each word of the search is named with how many passages it is in: ${head.slice(0, 120)}`);
    const words = page.getByTestId('ac-related-word');
    h.check((await words.count()) > 0, 'some words are offered');
    for (const w of await words.allInnerTexts()) {
      h.check(/\d+ passages?, \d+ without fare/.test(w) && /both near /.test(w), `each says what it adds and the words it shares: ${w.replace(/\s+/g, ' ')}`);
    }
    const all = await page.getByTestId('ac-related-found').innerText();
    h.check(/sometimes its opposite/.test(all) && /Nothing is added until you tick it/.test(all), 'the page says what the words are and that nothing is added by itself');
    h.check(!/\d+ ?%|score/i.test(all), 'and gives no score or percent');
    h.equal(await page.getByTestId('ac-related-add').isDisabled(), true, 'nothing can be added until a word is ticked');
    await axe('Auto Code, related words');
    await page.getByTestId('ac-related-found').scrollIntoViewIfNeeded();
    await page.screenshot({ path: `${ctx.shots}/autocode-related.png` });

    const first = (await words.first().locator('.ac-related-word').innerText()).trim();
    await words.first().locator('label').click();
    h.equal((await page.getByTestId('ac-related-add').innerText()).trim(), 'Add 1 word to the search', 'the button counts the ticked words');
    await page.getByTestId('ac-related-add').click();
    h.equal(await page.getByLabel('Words to find').inputValue(), `fare OR ${first}`, 'the ticked word is added to the search with OR');
    await page.getByTestId('ac-related-found').waitFor({ state: 'hidden' });
    h.check(new RegExp(`Find fare OR ${first} in ac-like`).test(await page.getByTestId('ac-readback').innerText()), 'and the run is read back with it');

    // A search that is more than words joined by OR has the word put beside the one it was offered for.
    await page.getByLabel('Words to find').fill('fare AND NOT garden');
    await page.getByTestId('ac-related-find').click();
    await page.getByTestId('ac-related-found').waitFor();
    await page.getByTestId('ac-related-word').first().locator('label').click();
    await page.getByTestId('ac-related-add').click();
    h.equal(await page.getByLabel('Words to find').inputValue(), `(fare OR ${first}) AND NOT garden`, 'the word goes beside the word it was offered for');

    // Words offered for an earlier search cannot be added to a later one.
    await page.getByTestId('ac-related-find').click();
    await page.getByTestId('ac-related-found').waitFor();
    await page.getByLabel('Words to find').fill('price');
    await page.getByTestId('ac-related-stale').waitFor();
    h.equal(await page.getByTestId('ac-related-add').isDisabled(), true, 'a changed search marks the words as offered for an earlier one');
    h.equal((await rpc('proposal.list', { status: 'pending' })).length, waiting, 'and looking for words put nothing in the queue');
  });
}
