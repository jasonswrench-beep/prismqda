// The AI Assistant, prompt packet: choose what to send, read and copy the exact text of the packet, then paste the answer back.
// Nothing is sent anywhere by this page. What leaves the computer is what the person pastes into another program.

import { useMemo, useRef, useState } from 'react';
import { Button, Checkbox, Radio, RadioGroup } from 'react-aria-components';
import { MAX_ANSWERS, MAX_LIMIT, MAX_PART_CHARS, MIN_PART_CHARS, outcomeSentences, packetArgs, packetSentences, suggestionLine } from '../../lib/ai';
import { buildAiPacket, goAi, goAutoCode, sendAiAnswer, setAi, setAiSetup, setSourceDoNotShare } from '../../state/actions';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import { Notice } from '../common';
import { NamesNotice } from '../NamesNotice';
import { StaleSet } from '../WorkingSet';
import { CheckPicker, codeChoices } from '../explore/shared';
import { AnswerForm, Box, PacketText, ScopeFields } from './shared';
import { num, rich, t, tn } from '../../i18n';

export function AiPacketTab(props: { mode: 'packet' | 'off' }) {
  const ai = useApp((s) => s.ai);
  const sources = useApp((s) => s.sources);
  const codes = useApp((s) => s.codes);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { setup, packet, model, answer, outcome, another } = ai;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);

  const off = props.mode === 'off';
  const sendable = useMemo(() => codeChoices(codes).filter((c) => {
    const code = codes.find((x) => x.id === c.id);
    return code !== undefined && code.ai_suggestible !== false && !code.do_not_share;
  }), [codes]);
  const keptBack = codes.filter((c) => c.status === 'active' && (c.ai_suggestible === false || c.do_not_share)).length;
  const marked = sources.filter((s) => s.do_not_share).length;
  // A whole document can be sent only when it may be shared and is words, not a picture.
  const wholeChoices = sources.filter((s) => !s.do_not_share && !s.image);
  const built = packetArgs(setup);

  const build = async (skip: number) => {
    setError(null);
    const form = packetArgs({ ...setup, skip });
    if ('problem' in form) {
      setError(form.problem);
      announce(form.problem, 'assertive');
      return;
    }
    setBusy('building');
    const setThen = appStore.get().workingSet;
    const r = await buildAiPacket(form.args);
    setBusy(null);
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiSetup({ skip });
    setAi({ packet: r.packet, packetSet: setThen, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: packetSentences(r.packet)[0] }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendAiAnswer(packet.run_id, model, answer, another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAi({ outcome: r.outcome, comparePacket: r.outcome.packet_id });
    announce(outcomeSentences(r.outcome).join(' '));
  };

  const again = () => {
    setAi({ packet: null, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
  };

  /** The same packet, for one more model. */
  const addAnother = () => {
    setAi({ model: '', answer: '', outcome: null, another: true, focusAnswer: true });
    setAnswerError(null);
  };

  return (
    <div className="ai-packet" data-testid="ai-packet-tab">
      <section className="ac-card" aria-labelledby="h-ai-choose">
        <h3 id="h-ai-choose" className="bk-h3">{t('Choose what to send')}</h3>
        <RadioGroup value={setup.whole ? 'whole' : 'passages'} onChange={(v) => setAiSetup({ whole: v === 'whole', skip: 0 })} className="field ac-radios ac-inline" aria-label={t('What to send')} data-testid="ai-what">
          <Radio value="passages" className="react-aria-Radio"><span>{t('Passages, one by one')}</span></Radio>
          <Radio value="whole" className="react-aria-Radio"><span>{t('One whole document, in order')}</span></Radio>
        </RadioGroup>
        {setup.whole ? (
          <>
            <div className="field">
              <label htmlFor="ai-document">{t('Document')}</label>
              <select id="ai-document" value={setup.documentId === null ? '' : String(setup.documentId)} onChange={(e) => setAiSetup({ documentId: e.target.value === '' ? null : Number(e.target.value), skip: 0 })} aria-describedby="ai-document-help" data-testid="ai-document">
                <option value="">{t('Choose a document…')}</option>
                {wholeChoices.map((s) => (
                  <option key={s.id} value={s.id}>{s.name}</option>
                ))}
              </select>
              <span id="ai-document-help" className="help">{t('Every passage goes in order, coded or not, so that the model reads each one with what comes before and after it. A document marked do not share, or a picture, cannot be chosen; a passage marked do not share is left out, and the packet says where.')}</span>
            </div>
            <div className="field">
              <label htmlFor="ai-part">{t('Characters in one part')}</label>
              <input id="ai-part" type="text" inputMode="numeric" value={setup.partSize} onChange={(e) => setAiSetup({ partSize: e.target.value, skip: 0 })} autoComplete="off" aria-describedby="ai-part-help" data-testid="ai-part" />
              <span id="ai-part-help" className="help">{t('A document longer than this goes in parts, each a packet of its own, and each part ends at the end of a passage. From {min} to {max}; most chatbots take 60,000 characters pasted at once. Make it smaller if a chatbot says the text is too long.', { min: num(MIN_PART_CHARS), max: num(MAX_PART_CHARS) })}</span>
            </div>
          </>
        ) : (
          <ScopeFields value={setup} onChange={setAiSetup} idPrefix="ai" />
        )}

        <div className="field">
          {rich("<span>Codes to ask about</span><x1/><span2>A code's name, definition, and criteria go in the packet.</span2>", { span: (inside) => <span id="ai-codes-label" className="ai-label">{inside}</span>, x1: <CheckPicker noun="codes" label={t('Codes to ask about')} choices={sendable} value={setup.codeIds} onChange={(ids) => setAiSetup({ codeIds: ids })} none={t('Every code that may be sent')} testId="ai-codes" />, span2: (inside) => <span className="help">{keptBack > 0 ? tn(keptBack, { one: '{codes} marked do not share or not for AI is never sent.', other: '{codes} marked do not share or not for AI are never sent.' }, { codes: tn(keptBack, { one: '{count} code', other: '{count} codes' }) }) + ' ' : ''}{inside}</span> })}
        </div>

        {setup.whole ? null : (
          <>
            <Checkbox isSelected={setup.onlyUncoded} onChange={(on) => setAiSetup({ onlyUncoded: on })} className="check" data-testid="ai-uncoded">
              <Box />{t('Leave out passages I have already coded')}</Checkbox>

            <div className="field">
              <label htmlFor="ai-limit">{t('How many passages')}</label>
              <input id="ai-limit" type="text" inputMode="numeric" value={setup.limit} onChange={(e) => setAiSetup({ limit: e.target.value })} autoComplete="off" aria-describedby="ai-limit-help" />
              <span id="ai-limit-help" className="help">{t('From 1 to {MAX_LIMIT}. A smaller packet is easier to read and easier for a chatbot to answer well. A passage is a sentence, a turn, or a paragraph, as the document is divided.', { MAX_LIMIT })}</span>
            </div>
          </>
        )}

        <details className="ai-private" data-testid="ai-private">
          <summary>{marked > 0 ? t('Documents that must never be sent ({marked} marked)', { marked: num(marked) }) : t('Documents that must never be sent')}
          </summary>
          <p className="help">{t('A document marked here is left out of every packet, whatever else is chosen.')}</p>
          {sources.length === 0 ? (
            <p className="muted">{t('There are no documents yet.')}</p>
          ) : (
            <ul className="ai-private-list">
              {sources.map((s) => (
                <li key={s.id}>
                  <Checkbox isSelected={s.do_not_share} onChange={(on) => void setSourceDoNotShare(s.id, on)} isDisabled={readOnly} className="check" aria-label={t('Never send {name}', { name: s.name })}>
                    <Box />
                    {s.name}
                  </Checkbox>
                </li>
              ))}
            </ul>
          )}
        </details>

        <div className="actions">
          <Button className="primary" onPress={() => void build(0)} isDisabled={busy !== null || readOnly || off} data-testid="ai-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        {'problem' in built && !error ? <p className="muted">{built.problem}</p> : null}
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-packet" data-testid="ai-packet">
            <h3 id="h-ai-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <StaleSet since={ai.packetSet} what="packet" />
            <ul className="ac-facts" data-testid="ai-packet-facts">
              {packetSentences(packet).map((t) => (
                <li key={t}>{t}</li>
              ))}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai">
              {packet.more_after > 0 && packet.document ? (
                <Button onPress={() => void build(packet.next_skip)} isDisabled={busy !== null || readOnly || off} data-testid="ai-next">{t('Build part {part} of {parts}', { part: num(packet.document.part + 1), parts: num(packet.document.parts) })}</Button>
              ) : packet.more_after > 0 ? (
                <Button onPress={() => void build(packet.next_skip)} isDisabled={busy !== null || readOnly || off} data-testid="ai-next">{t('Build the next packet ({passages} left)', { passages: tn(packet.more_after, { one: '{count} passage', other: '{count} passages' }) })}</Button>
              ) : null}
            </PacketText>
          </section>

          <section className="ac-card" aria-labelledby="h-ai-answer" data-testid="ai-answer-card">
            <h3 id="h-ai-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-outcome">
                  {outcomeSentences(outcome).map((t) => (
                    <li key={t}>{t}</li>
                  ))}
                </ul>
                {outcome.rejected.length > 0 ? (
                  <>
                    <p className="ac-examples-title">{t('What the check refused:')}</p>
                    <ul className="ai-refused" aria-label={t('Suggestions the check refused')} data-testid="ai-refused">
                      {outcome.rejected.map((r) => (
                        <li key={r.number}>{suggestionLine(r)}</li>
                      ))}
                    </ul>
                  </>
                ) : null}
                <div className="actions">
                  {outcome.batch ? (
                    <Button className="primary" onPress={() => goAutoCode('queue', outcome.batch)} data-testid="ai-review">{t('Review the suggestions')}</Button>
                  ) : null}
                  {outcome.answers > 1 ? <Button onPress={() => goAi('compare')} data-testid="ai-compare-open">{t('Compare the answers')}</Button> : null}
                  {outcome.answers < MAX_ANSWERS ? <Button onPress={addAnother} isDisabled={readOnly} data-testid="ai-another">{t('Add another model’s answer')}</Button> : null}
                  <Button onPress={again} data-testid="ai-again">{t('Start another packet')}</Button>
                </div>
              </>
            ) : (
              <>
                {another ? <p className="ai-reassure" data-testid="ai-another-note">{t('Take the same text above to another model and paste its answer here. It is checked on its own and kept beside the earlier answer.')}</p> : null}
                <AnswerForm
                  idPrefix="ai"
                  help={t('Copy the model’s whole reply, whatever words surround the list. Anything the packet did not ask about, a quote that is not word for word in its passage, or a code that was not in the packet is refused.')}
                  model={model}
                  answer={answer}
                  onChange={setAi}
                  onSend={() => void send()}
                  sendLabel={t('Check the answer and send it to the review queue')}
                  sending={busy === 'sending'}
                  disabled={busy !== null || readOnly}
                  error={answerError}
                />
              </>
            )}
          </section>
        </>
      ) : null}
    </div>
  );
}
