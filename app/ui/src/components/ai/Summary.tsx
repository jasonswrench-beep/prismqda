// A summary of one code's passages (decision 213): a packet holds the code and its coded passages, a model writes a few points with the
// words that bear each out, and only points with a quotation found word for word come back. Each quotation opens at its place. A summary
// changes nothing in the project; it is read beside the passages, and can be copied as text.

import { useEffect, useMemo, useRef, useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { MAX_ANSWERS, MAX_LIMIT, refusedLine, summaryArgs, summaryOutcomeSentences, summarySentences, summaryText } from '../../lib/ai';
import { formatWhen } from '../../lib/eventWording';
import { buildSummaryPacket, openAt, sendSummaryAnswer, setAi, setAiSummary } from '../../state/actions';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { AiCodeSummary, AiRunRow, SummaryAnswer } from '../../types';
import { Notice } from '../common';
import { codeChoices } from '../explore/shared';
import { NamesNotice } from '../NamesNotice';
import { StaleSet } from '../WorkingSet';
import { AnswerForm, PacketText, ScopeFields } from './shared';
import { num, t, tn } from '../../i18n';

export function AiSummary(props: { mode: 'packet' | 'off'; runs: AiRunRow[] | null }) {
  const summary = useApp((s) => s.ai.summary);
  const codes = useApp((s) => s.codes);
  const me = useApp((s) => s.project?.me ?? null);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { setup, packet, outcome } = summary;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);
  const off = props.mode === 'off';

  const sendable = useMemo(() => codeChoices(codes).filter((c) => {
    const code = codes.find((x) => x.id === c.id);
    return code !== undefined && code.status === 'active' && code.ai_suggestible !== false && !code.do_not_share;
  }), [codes]);

  const build = async (skip: number) => {
    setError(null);
    const form = summaryArgs({ ...setup, skip }, me);
    const setThen = appStore.get().workingSet;
    if (!('problem' in form)) setBusy('building');
    const r = 'problem' in form ? form : await buildSummaryPacket(form.args);
    setBusy(null);
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiSummary({ setup: { ...setup, skip }, packet: r.packet, packetSet: setThen, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: summarySentences(r.packet)[0] }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendSummaryAnswer(packet.run_id, summary.model, summary.answer, summary.another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiSummary({ outcome: r.outcome, open: r.outcome.packet_id });
    announce(summaryOutcomeSentences(r.outcome).join(' '));
  };

  const answered = (props.runs ?? []).filter((r) => r.task === 'summarize_code' && r.answered && r.answer_of == null);
  const openId = summary.open !== null && answered.some((r) => r.id === summary.open) ? summary.open : (answered[0]?.id ?? null);

  return (
    <div data-testid="ai-summary-tab">
      <section className="ac-card" aria-labelledby="h-ai-summary-choose">
        <h3 id="h-ai-summary-choose" className="bk-h3">{t('Choose the code to summarize')}</h3>
        <p className="help">{t('The packet holds one code, what the codebook says about it, and the passages coded with it. A model is asked for a few points, each with the exact words that bear it out. Every quotation is checked against your documents: one that is not there is refused, and so is a point left with none. The points themselves are the model’s reading; read the passages before you rely on them.')}</p>
        <div className="field">
          <label htmlFor="ai-summary-code">{t('Code')}</label>
          <select id="ai-summary-code" value={setup.codeId === null ? '' : String(setup.codeId)} onChange={(e) => setAiSummary({ setup: { ...setup, codeId: e.target.value === '' ? null : Number(e.target.value), skip: 0 } })} data-testid="ai-summary-code">
            <option value="">{t('Choose a code…')}</option>
            {sendable.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
          </select>
        </div>
        <ScopeFields value={setup} onChange={(p) => setAiSummary({ setup: { ...setup, ...p } })} idPrefix="ai-summary" />
        <div className="field">
          <label className="ai-check">
            <input type="checkbox" checked={setup.onlyMine} onChange={(e) => setAiSummary({ setup: { ...setup, onlyMine: e.target.checked } })} disabled={me === null} data-testid="ai-summary-mine" />
            {' '}{t('Only my own codings')}
          </label>
          <span className="help">{t('Otherwise the passages every coder coded with it are sent, each passage once.')}</span>
        </div>
        <div className="field">
          <label htmlFor="ai-summary-limit">{t('How many passages')}</label>
          <input id="ai-summary-limit" type="text" inputMode="numeric" value={setup.limit} onChange={(e) => setAiSummary({ setup: { ...setup, limit: e.target.value } })} autoComplete="off" aria-describedby="ai-summary-limit-help" />
          <span id="ai-summary-limit-help" className="help">{t('From 1 to {MAX_LIMIT}, in the order of your documents. A summary of the first passages only says nothing about the rest.', { MAX_LIMIT })}</span>
        </div>
        <div className="actions">
          <Button className="primary" onPress={() => void build(0)} isDisabled={busy !== null || readOnly || off} data-testid="ai-summary-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-summary-packet">
            <h3 id="h-ai-summary-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <StaleSet since={summary.packetSet} what="packet" />
            <ul className="ac-facts" data-testid="ai-summary-facts">
              {summarySentences(packet).map((s) => <li key={s}>{s}</li>)}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai-summary">
              {packet.more_after > 0 ? (
                <Button onPress={() => void build(packet.next_skip)} isDisabled={busy !== null || readOnly || off}>{t('Build the next packet ({passages} left)', { passages: tn(packet.more_after, { one: '{count} passage', other: '{count} passages' }) })}</Button>
              ) : null}
            </PacketText>
          </section>
          <section className="ac-card" aria-labelledby="h-ai-summary-answer" data-testid="ai-summary-answer-card">
            <h3 id="h-ai-summary-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-summary-outcome">
                  {summaryOutcomeSentences(outcome).map((s) => <li key={s}>{s}</li>)}
                </ul>
                <div className="actions">
                  <Button onPress={() => { setAnswerError(null); setAiSummary({ outcome: null, model: '', answer: '', another: true }); setAi({ focusAnswer: true }); }} isDisabled={readOnly || outcome.answers >= MAX_ANSWERS} data-testid="ai-summary-another">{t('Add another model’s answer')}</Button>
                </div>
              </>
            ) : (
              <AnswerForm
                idPrefix="ai-summary"
                help={t('Copy the model’s whole reply, whatever words surround the list. A quotation that is not found word for word in the passage it names is refused, and so is a point left with no quotation.')}
                model={summary.model}
                answer={summary.answer}
                onChange={setAiSummary}
                onSend={() => void send()}
                sendLabel={t('Check the answer')}
                sending={busy === 'sending'}
                disabled={busy !== null || readOnly}
                error={answerError}
              />
            )}
          </section>
        </>
      ) : null}

      {openId !== null ? <Results packetId={openId} answered={answered} /> : null}
    </div>
  );
}

function Results(props: { packetId: number; answered: AiRunRow[] }) {
  const { packetId } = props;
  const version = useApp((s) => s.dataVersion);
  const [data, setData] = useState<AiCodeSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    call('ai.summary', { run_id: packetId })
      .then((r) => {
        if (!live) return;
        setData(r);
        setError(null);
      })
      .catch((e) => live && setError(toApiError(e).message));
    return () => {
      live = false;
    };
  }, [packetId, version]);

  if (error) return <Notice>{error}</Notice>;
  if (!data) return <p className="muted" role="status">{t('Loading the summary…')}</p>;
  return (
    <section aria-labelledby="h-ai-summary-results" data-testid="ai-summary-results">
      <h3 id="h-ai-summary-results" className="bk-h3">{t('Summary of {code}', { code: data.code_name })}</h3>
      {props.answered.length > 1 ? (
        <div className="field">
          <label htmlFor="ai-summary-open">{t('Packet')}</label>
          <select id="ai-summary-open" value={String(packetId)} onChange={(e) => setAiSummary({ open: Number(e.target.value) })}>
            {props.answered.map((p) => <option key={p.id} value={p.id}>{t('Packet {id}, built {when}', { id: p.id, when: formatWhen(p.created_at) })}</option>)}
          </select>
        </div>
      ) : null}
      <p className="muted">
        {data.coder_name === null
          ? t('From {count} coded {code} by every coder, built {when}.', { count: tn(data.passages, { one: '{count} passage', other: '{count} passages' }), code: data.code_name, when: formatWhen(data.built_at) })
          : t('From {count} coded {code} by {coder}, built {when}.', { count: tn(data.passages, { one: '{count} passage', other: '{count} passages' }), code: data.code_name, coder: data.coder_name, when: formatWhen(data.built_at) })}
      </p>
      {data.answers.map((a) => <Answer key={a.run_id} summary={data} answer={a} />)}
    </section>
  );
}

function Answer(props: { summary: AiCodeSummary; answer: SummaryAnswer }) {
  const { summary, answer } = props;
  const [copied, setCopied] = useState(false);
  const headingId = `h-ai-summary-${answer.run_id}`;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(summaryText(summary, answer));
      setCopied(true);
      announce(t('The summary was copied as text, with the model named and each quotation’s document.'));
    } catch {
      announce(t('The summary could not be copied.'), 'assertive');
    }
  };
  return (
    <section className="ac-card" aria-labelledby={headingId} data-testid="ai-summary-answer">
      <h4 id={headingId} className="bk-h4">{t('Written by {model}', { model: answer.label })}</h4>
      {answer.points.length === 0 ? (
        <p className="help">{t('No point of this answer had a quotation found in the passages, so none is shown.')}</p>
      ) : (
        <ol className="ai-points" aria-label={t('Points by {model}', { model: answer.label })}>
          {answer.points.map((p, i) => (
            <li key={i} data-testid="ai-summary-point">
              <p className="ai-point">{p.point}</p>
              <ul className="ai-quotes" aria-label={t('Quotations for point {number}', { number: num(i + 1) })}>
                {p.quotes.map((q, j) => (
                  <li key={j} data-testid="ai-summary-quote">
                    <blockquote className="ac-passage"><mark className="ac-words">{q.text}</mark></blockquote>
                    <span className="muted">{q.source_name}</span>{' '}
                    {q.source_name !== '' ? (
                      <Button className="bk-link" onPress={() => void openAt(q.source_id, q.start, q.end)} aria-label={t('Open {source_name} at: {what}', { source_name: q.source_name, what: q.text })}>{t('Open at source')}</Button>
                    ) : null}
                    {!q.exact ? <span className="muted"> {t('(opens at its whole passage: the words hold a replaced name, or the document has changed)')}</span> : null}
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      )}
      {answer.refused.length > 0 ? (
        <details>
          <summary>{tn(answer.refused.length, { one: '{count} thing the check refused', other: '{count} things the check refused' })}</summary>
          <ul className="ai-refused">
            {answer.refused.map((r, i) => <li key={i}>{refusedLine(r)}</li>)}
          </ul>
        </details>
      ) : null}
      <div className="actions">
        <Button onPress={() => void copy()} isDisabled={answer.points.length === 0} data-testid="ai-summary-copy">{copied ? t('Copied') : t('Copy as text')}</Button>
      </div>
    </section>
  );
}
