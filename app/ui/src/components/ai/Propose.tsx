// Codes proposed by several models from the same passages (decision 219): a packet holds passages of the documents and, if the person
// wants, the names of the codes they have already. Each model the packet is taken to proposes codes, each with a definition and quotations
// that are checked word for word. Their codes are laid side by side, with names that read alike shown together. Nothing is made on a
// model's word: the person settles a code's name, definition and place, and makes it, with no codings. Undo takes a made code back.

import { useMemo, useEffect, useRef, useState } from 'react';
import { Button, Checkbox } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { MAX_ANSWERS, MAX_LIMIT, proposeArgs, proposeOutcomeSentences, proposeSentences, refusedProposeLine } from '../../lib/ai';
import { formatWhen } from '../../lib/eventWording';
import { nextColor } from '../../lib/labels';
import { bumpData, buildProposePacket, goTo, openAt, refreshCodes, selectCode, sendProposeAnswer, setAi, setAiPropose } from '../../state/actions';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { AiRunRow, ProposeAnswer, ProposedCode, ProposedCodes } from '../../types';
import { Notice } from '../common';
import { codeChoices } from '../explore/shared';
import { NamesNotice } from '../NamesNotice';
import { AnswerForm, Box, PacketText, ScopeFields } from './shared';
import { t, tn } from '../../i18n';

export function AiPropose(props: { mode: 'packet' | 'off'; runs: AiRunRow[] | null }) {
  const state = useApp((s) => s.ai.propose);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { setup, packet, outcome } = state;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);
  const off = props.mode === 'off';

  const build = async (skip = 0) => {
    setError(null);
    const r = proposeArgs({ ...setup, skip });
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setBusy('building');
    const b = await buildProposePacket(r.args);
    setBusy(null);
    if ('problem' in b) {
      setError(b.problem);
      announce(b.problem, 'assertive');
      return;
    }
    setAiPropose({ setup: { ...setup, skip }, packet: b.packet, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: proposeSentences(b.packet)[0] }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendProposeAnswer(packet.run_id, state.model, state.answer, state.another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiPropose({ outcome: r.outcome, open: r.outcome.packet_id });
    announce(proposeOutcomeSentences(r.outcome).join(' '));
  };

  const answered = (props.runs ?? []).filter((r) => r.task === 'propose_codes' && r.answered && r.answer_of == null);
  const openId = state.open !== null && answered.some((r) => r.id === state.open) ? state.open : (answered[0]?.id ?? null);

  return (
    <div data-testid="ai-propose-tab">
      <section className="ac-card" aria-labelledby="h-ai-propose-choose">
        <h3 id="h-ai-propose-choose" className="bk-h3">{t('Choose the passages')}</h3>
        <p className="help">{t('For building a codebook from your data. The packet holds passages of your documents, and, if you wish, the names of the codes you have already. A model is asked for a short list of codes the passages call for, each with a definition and quotations that show it. Take the same packet to several models and their codes are laid side by side, with names that read alike shown together. Every quotation is checked against your documents. Nothing is made on a model’s word: you settle each code’s name, definition and place, and make it. A code is made with no codings; its quotations open where they are, for you to code.')}</p>
        <ScopeFields value={setup} onChange={(p) => setAiPropose({ setup: { ...setup, ...p, skip: 0 } })} idPrefix="ai-propose" />
        <div className="field">
          <Checkbox isSelected={setup.onlyUncoded} onChange={(on) => setAiPropose({ setup: { ...setup, onlyUncoded: on, skip: 0 } })} className="check" data-testid="ai-propose-uncoded">
            <Box />{t('Only passages I have not coded')}
          </Checkbox>
        </div>
        <div className="field">
          <Checkbox isSelected={setup.tellCodes} onChange={(on) => setAiPropose({ setup: { ...setup, tellCodes: on } })} className="check" data-testid="ai-propose-tell">
            <Box />{t('Tell the model the names of my codes, so it proposes others')}
          </Checkbox>
          <span className="help">{t('Codes marked do not share are never told. Leave this off to see what a model makes of the passages without your codebook.')}</span>
        </div>
        <div className="field">
          <label htmlFor="ai-propose-limit">{t('How many passages')}</label>
          <input id="ai-propose-limit" type="text" inputMode="numeric" value={setup.limit} onChange={(e) => setAiPropose({ setup: { ...setup, limit: e.target.value } })} autoComplete="off" aria-describedby="ai-propose-limit-help" />
          <span id="ai-propose-limit-help" className="help">{t('From 5 to {MAX_LIMIT}, in the order of your documents.', { MAX_LIMIT })}</span>
        </div>
        <div className="actions">
          <Button className="primary" onPress={() => void build()} isDisabled={busy !== null || readOnly || off} data-testid="ai-propose-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-propose-packet">
            <h3 id="h-ai-propose-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <ul className="ac-facts" data-testid="ai-propose-facts">
              {proposeSentences(packet).map((s) => <li key={s}>{s}</li>)}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai-propose">
              {packet.more_after > 0 ? (
                <Button onPress={() => void build(packet.next_skip)} isDisabled={busy !== null || readOnly} data-testid="ai-propose-next">{t('Build a packet of the next passages')}</Button>
              ) : null}
            </PacketText>
          </section>
          <section className="ac-card" aria-labelledby="h-ai-propose-answer" data-testid="ai-propose-answer-card">
            <h3 id="h-ai-propose-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-propose-outcome">
                  {proposeOutcomeSentences(outcome).map((s) => <li key={s}>{s}</li>)}
                </ul>
                <div className="actions">
                  <Button onPress={() => { setAnswerError(null); setAiPropose({ outcome: null, model: '', answer: '', another: true }); setAi({ focusAnswer: true }); }} isDisabled={readOnly || outcome.answers >= MAX_ANSWERS} data-testid="ai-propose-another">{t('Add another model’s answer')}</Button>
                </div>
              </>
            ) : (
              <AnswerForm
                idPrefix="ai-propose"
                help={t('Copy the model’s whole reply, whatever words surround the list. A quotation that is not in its passage word for word is refused, and so is a code left with none.')}
                model={state.model}
                answer={state.answer}
                onChange={setAiPropose}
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

      {openId !== null ? <Results packetId={openId} answered={answered} readOnly={readOnly} /> : null}
    </div>
  );
}

function Results(props: { packetId: number; answered: AiRunRow[]; readOnly: boolean }) {
  const { packetId } = props;
  const version = useApp((s) => s.dataVersion);
  const [data, setData] = useState<ProposedCodes | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    call('ai.proposed', { run_id: packetId })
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
  if (!data) return <p className="muted" role="status">{t('Loading the proposed codes…')}</p>;
  // Who proposed what, to tell beside a code the codes of other answers whose names read alike.
  const byKey = new Map(data.answers.flatMap((a) => a.codes.map((c) => [c.key, { model: a.label, name: c.name }] as const)));
  return (
    <section aria-labelledby="h-ai-propose-results" data-testid="ai-propose-results">
      <h3 id="h-ai-propose-results" className="bk-h3">{t('Proposed codes')}</h3>
      {props.answered.length > 1 ? (
        <div className="field">
          <label htmlFor="ai-propose-open">{t('Packet')}</label>
          <select id="ai-propose-open" value={String(packetId)} onChange={(e) => setAiPropose({ open: Number(e.target.value) })}>
            {props.answered.map((p) => <option key={p.id} value={p.id}>{t('Packet {id}, built {when}', { id: p.id, when: formatWhen(p.created_at) })}</option>)}
          </select>
        </div>
      ) : null}
      <p className="muted">{t('From {count}, built {when}.', { count: tn(data.passages, { one: '{count} passage', other: '{count} passages' }), when: formatWhen(data.built_at) })}</p>
      <div className={data.answers.length > 1 ? 'ai-propose-columns' : undefined}>
        {data.answers.map((a) => <Answer key={a.run_id} answer={a} byKey={byKey} packetId={data.packet_id} disabled={props.readOnly} />)}
      </div>
    </section>
  );
}

function Answer(props: { answer: ProposeAnswer; byKey: Map<string, { model: string; name: string }>; packetId: number; disabled: boolean }) {
  const { answer } = props;
  const headingId = `h-ai-propose-${answer.run_id}`;
  return (
    <section className="ac-card" aria-labelledby={headingId} data-testid="ai-propose-answer">
      <h4 id={headingId} className="bk-h4">{t('Proposed by {model}', { model: answer.label })}</h4>
      {answer.codes.length === 0 ? <p className="help">{t('No code of this answer passed the check.')}</p> : null}
      {answer.codes.map((c) => <Proposal key={c.key} code={c} byKey={props.byKey} packetId={props.packetId} disabled={props.disabled} />)}
      {answer.refused.length > 0 ? (
        <details>
          <summary>{tn(answer.refused.length, { one: '{count} thing the check refused', other: '{count} things the check refused' })}</summary>
          <ul className="ai-refused">
            {answer.refused.map((r, i) => <li key={i}>{refusedProposeLine(r)}</li>)}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function Proposal(props: { code: ProposedCode; byKey: Map<string, { model: string; name: string }>; packetId: number; disabled: boolean }) {
  const { code } = props;
  const codes = useApp((s) => s.codes);
  const madeName = useApp((s) => (code.made === null ? null : (s.codes.find((c) => c.id === code.made)?.name ?? null)));
  const existingName = useApp((s) => (code.existing === null ? null : (s.codes.find((c) => c.id === code.existing)?.name ?? null)));
  const [open, setOpen] = useState(false);
  const [name, setName] = useState(code.name);
  const [definition, setDefinition] = useState(code.definition);
  const [parent, setParent] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const id = `ai-propose-${code.key.replace('.', '-')}`;
  const places = useMemo(() => codeChoices(codes).filter((c) => codes.find((x) => x.id === c.id)?.status === 'active'), [codes]);
  const alike = code.alike.map((k) => props.byKey.get(k)).filter((x): x is { model: string; name: string } => x !== undefined);

  const make = async () => {
    setProblem(null);
    setBusy(true);
    try {
      const color = nextColor(appStore.get().codes);
      await call('ai.propose_make', { run_id: props.packetId, key: code.key, name, definition, parent_id: parent === '' ? null : Number(parent), color });
      await refreshCodes();
      bumpData();
      announce(t('Made the code {name}, with no codings yet. Its quotations open where they are, for you to code. Undo takes it back.', { name: name.trim() }));
    } catch (e) {
      const said = toApiError(e).message;
      setProblem(said);
      announce(said, 'assertive');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="ai-split-proposal" data-testid="ai-propose-code" role="group" aria-labelledby={`${id}-h`}>
      <h5 id={`${id}-h`} className="bk-h4 ai-split-h">{code.name}</h5>
      {code.definition ? <p>{code.definition}</p> : null}
      {alike.length > 0 ? (
        <p className="muted" data-testid="ai-propose-alike">{t('Also proposed by {list}.', { list: alike.map((a) => (a.name === code.name ? a.model : t('{model} as {name}', { model: a.model, name: a.name }))).join('; ') })}</p>
      ) : null}
      {existingName !== null ? <p className="muted" data-testid="ai-propose-existing">{t('Your codebook has a code named {name} already.', { name: existingName })}</p> : null}
      <ul className="ai-quotes" aria-label={t('Quotations for {name}', { name: code.name })}>
        {code.quotes.map((q, j) => (
          <li key={j}>
            <blockquote className="ac-passage"><mark className="ac-words">{q.text}</mark></blockquote>
            <span className="muted">{q.source_name}</span>{' '}
            {q.source_name !== '' ? (
              <Button className="bk-link" onPress={() => void openAt(q.source_id, q.start, q.end)} aria-label={t('Open {source_name} at: {what}', { source_name: q.source_name, what: q.text })}>{t('Open at source')}</Button>
            ) : null}
          </li>
        ))}
      </ul>
      {code.made !== null ? (
        <p data-testid="ai-propose-made">
          {madeName !== null && madeName !== code.name ? t('Made as {name}.', { name: madeName }) : t('Made.')}{' '}
          <Button className="bk-link" onPress={() => { selectCode(code.made!); goTo('codebook'); }}>{t('Open it in the codebook')}</Button>
        </p>
      ) : !open ? (
        <div className="actions">
          <Button onPress={() => setOpen(true)} isDisabled={props.disabled} data-testid="ai-propose-choose">{t('Add to my codebook…')}</Button>
        </div>
      ) : (
        <>
          <div className="field">
            <label htmlFor={`${id}-name`}>{t('Name')}</label>
            <input id={`${id}-name`} type="text" value={name} onChange={(e) => setName(e.target.value)} autoComplete="off" disabled={props.disabled} data-testid="ai-propose-name" />
          </div>
          <div className="field">
            <label htmlFor={`${id}-def`}>{t('Definition')}</label>
            <textarea id={`${id}-def`} rows={2} value={definition} onChange={(e) => setDefinition(e.target.value)} disabled={props.disabled} />
          </div>
          <div className="field">
            <label htmlFor={`${id}-parent`}>{t('Place in the codebook')}</label>
            <select id={`${id}-parent`} value={parent} onChange={(e) => setParent(e.target.value)} disabled={props.disabled} data-testid="ai-propose-parent">
              <option value="">{t('At the top level')}</option>
              {places.map((c) => <option key={c.id} value={c.id}>{t('Under {name}', { name: c.label })}</option>)}
            </select>
          </div>
          <div className="actions">
            <Button className="primary" onPress={() => void make()} isDisabled={props.disabled || busy || name.trim() === ''} data-testid="ai-propose-make">
              {busy ? t('Making…') : t('Make the code {name}', { name: name.trim() || code.name })}
            </Button>
            <Button onPress={() => setOpen(false)} isDisabled={busy}>{t('Cancel')}</Button>
          </div>
          {problem ? <Notice>{problem}</Notice> : null}
        </>
      )}
    </div>
  );
}
