// Splitting a code that has grown too broad (decision 217): a packet holds one code, what the codebook says about it and its coded passages,
// and a model proposes two to five narrower codes with the passages that belong to each. Nothing is made on the model's word: the person
// reads each proposal, settles its name and definition, ticks the passages to move, and makes it under the broad code. One Undo takes a
// made code back, with every coding it took.

import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Checkbox } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { MAX_ANSWERS, refusedSplitLine, splitOutcomeSentences, splitSentences } from '../../lib/ai';
import { formatWhen } from '../../lib/eventWording';
import { bumpData, buildSplitPacket, goTo, openAt, refreshCodes, reloadCodings, selectCode, sendSplitAnswer, setAi, setAiSplit } from '../../state/actions';
import { announce } from '../../state/announce';
import { useApp } from '../../state/app';
import type { AiRunRow, ProposedSubcode, SplitAnswer, SplitCheck, SplitPassage } from '../../types';
import { Notice } from '../common';
import { codeChoices } from '../explore/shared';
import { NamesNotice } from '../NamesNotice';
import { AnswerForm, Box, PacketText } from './shared';
import { t, tn } from '../../i18n';

const passagesOf = (n: number): string => tn(n, { one: '{count} passage', other: '{count} passages' });

export function AiSplit(props: { mode: 'packet' | 'off'; runs: AiRunRow[] | null }) {
  const state = useApp((s) => s.ai.split);
  const codes = useApp((s) => s.codes);
  const me = useApp((s) => s.project?.me ?? null);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { packet, outcome } = state;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);
  const off = props.mode === 'off';

  const sendable = useMemo(() => codeChoices(codes).filter((c) => {
    const code = codes.find((x) => x.id === c.id);
    return code !== undefined && code.status === 'active' && code.kind !== 'theme' && code.ai_suggestible !== false && !code.do_not_share;
  }), [codes]);

  const build = async () => {
    setError(null);
    if (state.codeId === null) {
      const said = t('Choose the code to split.');
      setError(said);
      announce(said, 'assertive');
      return;
    }
    setBusy('building');
    const r = await buildSplitPacket({ code_id: state.codeId, ...(state.onlyMine && me !== null ? { coder_id: me } : {}) });
    setBusy(null);
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiSplit({ packet: r.packet, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: splitSentences(r.packet)[0] }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendSplitAnswer(packet.run_id, state.model, state.answer, state.another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiSplit({ outcome: r.outcome, open: r.outcome.packet_id });
    announce(splitOutcomeSentences(r.outcome).join(' '));
  };

  const answered = (props.runs ?? []).filter((r) => r.task === 'split_code' && r.answered && r.answer_of == null);
  const openId = state.open !== null && answered.some((r) => r.id === state.open) ? state.open : (answered[0]?.id ?? null);

  return (
    <div data-testid="ai-split-tab">
      <section className="ac-card" aria-labelledby="h-ai-split-choose">
        <h3 id="h-ai-split-choose" className="bk-h3">{t('Choose the code to split')}</h3>
        <p className="help">{t('For a code that has grown too broad. The packet holds the code, what the codebook says about it, and the passages coded with it. A model is asked for two to five narrower codes, each with a name, a definition and the passages that belong to it. Nothing is made on its word: you read each one, change its name and definition as you see fit, tick the passages to move, and make it under the code. The passages you leave keep the code.')}</p>
        <div className="field">
          <label htmlFor="ai-split-code">{t('Code')}</label>
          <select id="ai-split-code" value={state.codeId === null ? '' : String(state.codeId)} onChange={(e) => setAiSplit({ codeId: e.target.value === '' ? null : Number(e.target.value) })} data-testid="ai-split-code">
            <option value="">{t('Choose a code…')}</option>
            {sendable.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
          </select>
        </div>
        <div className="field">
          <Checkbox isSelected={state.onlyMine} onChange={(on) => setAiSplit({ onlyMine: on })} isDisabled={me === null} className="check" data-testid="ai-split-mine">
            <Box />{t('Only my own codings')}
          </Checkbox>
          <span className="help">{t('Otherwise the passages every coder coded with it are sent, each passage once, and every coder’s coding of a ticked passage moves.')}</span>
        </div>
        <div className="actions">
          <Button className="primary" onPress={() => void build()} isDisabled={busy !== null || readOnly || off} data-testid="ai-split-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-split-packet">
            <h3 id="h-ai-split-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <ul className="ac-facts" data-testid="ai-split-facts">
              {splitSentences(packet).map((s) => <li key={s}>{s}</li>)}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai-split" />
          </section>
          <section className="ac-card" aria-labelledby="h-ai-split-answer" data-testid="ai-split-answer-card">
            <h3 id="h-ai-split-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-split-outcome">
                  {splitOutcomeSentences(outcome).map((s) => <li key={s}>{s}</li>)}
                </ul>
                <div className="actions">
                  <Button onPress={() => { setAnswerError(null); setAiSplit({ outcome: null, model: '', answer: '', another: true }); setAi({ focusAnswer: true }); }} isDisabled={readOnly || outcome.answers >= MAX_ANSWERS} data-testid="ai-split-another">{t('Add another model’s answer')}</Button>
                </div>
              </>
            ) : (
              <AnswerForm
                idPrefix="ai-split"
                help={t('Copy the model’s whole reply, whatever words surround the list. A narrower code without a name of its own or without passages of the packet is refused, and so is a passage it gives that another narrower code already took.')}
                model={state.model}
                answer={state.answer}
                onChange={setAiSplit}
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
  const [data, setData] = useState<SplitCheck | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    call('ai.split', { run_id: packetId })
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
  const byItem = new Map(data.passages.map((p) => [p.item, p]));
  const taken = new Set(data.answers.flatMap((a) => a.groups.flatMap((g) => g.items)));
  const left = data.passages.filter((p) => !taken.has(p.item));
  const active = data.code_status === 'active';
  return (
    <section aria-labelledby="h-ai-split-results" data-testid="ai-split-results">
      <h3 id="h-ai-split-results" className="bk-h3">{t('Narrower codes for {code}', { code: data.code_name })}</h3>
      {props.answered.length > 1 ? (
        <div className="field">
          <label htmlFor="ai-split-open">{t('Packet')}</label>
          <select id="ai-split-open" value={String(packetId)} onChange={(e) => setAiSplit({ open: Number(e.target.value) })}>
            {props.answered.map((p) => <option key={p.id} value={p.id}>{t('Packet {id}, built {when}', { id: p.id, when: formatWhen(p.created_at) })}</option>)}
          </select>
        </div>
      ) : null}
      <p className="muted">{t('From {count} coded {code}, built {when}.', { count: passagesOf(data.passages.length), code: data.code_name, when: formatWhen(data.built_at) })}</p>
      {!active ? <Notice kind="warning">{t('{code} is {status} now, so nothing more can be made from this packet.', { code: data.code_name, status: data.code_status })}</Notice> : null}
      {active && data.code_changed ? <p className="help">{t('The name or definition of {code} has changed since the packet was built.', { code: data.code_name })}</p> : null}
      {data.answers.map((a) => <Answer key={a.run_id} check={data} answer={a} byItem={byItem} disabled={props.readOnly || !active} />)}
      {left.length > 0 ? (
        <details className="ac-card" data-testid="ai-split-left">
          <summary>{tn(left.length, { one: '{count} passage no proposal takes; it stays with {code}', other: '{count} passages no proposal takes; they stay with {code}' }, { code: data.code_name })}</summary>
          <ul className="ai-quotes">
            {left.map((p) => <li key={p.item}><Passage p={p} /></li>)}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function Answer(props: { check: SplitCheck; answer: SplitAnswer; byItem: Map<string, SplitPassage>; disabled: boolean }) {
  const { answer } = props;
  const headingId = `h-ai-split-${answer.run_id}`;
  return (
    <section className="ac-card" aria-labelledby={headingId} data-testid="ai-split-answer">
      <h4 id={headingId} className="bk-h4">{t('Proposed by {model}', { model: answer.label })}</h4>
      {answer.groups.length === 0 ? <p className="help">{t('No narrower code of this answer passed the check.')}</p> : null}
      {answer.groups.map((g) => <Proposal key={g.key} check={props.check} group={g} byItem={props.byItem} disabled={props.disabled} />)}
      {answer.refused.length > 0 ? (
        <details>
          <summary>{tn(answer.refused.length, { one: '{count} thing the check refused', other: '{count} things the check refused' })}</summary>
          <ul className="ai-refused">
            {answer.refused.map((r, i) => <li key={i}>{refusedSplitLine(r)}</li>)}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function Passage(props: { p: SplitPassage }) {
  const { p } = props;
  return (
    <>
      <blockquote className="ac-passage">{p.words}</blockquote>
      <span className="muted">{p.item} · {p.source_name}</span>{' '}
      {p.source_name !== '' ? (
        <Button className="bk-link" onPress={() => void openAt(p.source_id, p.start, p.end)} aria-label={t('Open {source_name} at: {what}', { source_name: p.source_name, what: p.words })}>{t('Open at source')}</Button>
      ) : null}
    </>
  );
}

function Proposal(props: { check: SplitCheck; group: ProposedSubcode; byItem: Map<string, SplitPassage>; disabled: boolean }) {
  const { check, group, byItem } = props;
  const madeName = useApp((s) => (group.made === null ? null : (s.codes.find((c) => c.id === group.made)?.name ?? null)));
  const [name, setName] = useState(group.name);
  const [definition, setDefinition] = useState(group.definition);
  // A passage that no longer has the broad code cannot move, so it starts unticked.
  const [ticked, setTicked] = useState<Set<string>>(() => new Set(group.items.filter((i) => byItem.get(i)?.coded)));
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const id = `ai-split-${group.key.replace('.', '-')}`;
  const movable = group.items.filter((i) => byItem.get(i)?.coded);
  const chosen = movable.filter((i) => ticked.has(i));

  const make = async () => {
    setProblem(null);
    setBusy(true);
    try {
      const done = await call('ai.split_apply', { run_id: check.packet_id, groups: [{ key: group.key, name, definition, items: chosen }] });
      const made = done.made[0];
      let said = t('Made {name} under {code} and moved {codings} to it. Undo takes it back.', { name: made?.name ?? name, code: check.code_name, codings: tn(done.moved, { one: '{count} coding', other: '{count} codings' }) });
      if (done.not_found > 0) said += ` ${tn(done.not_found, { one: '{count} ticked passage no longer had the code, so it was left.', other: '{count} ticked passages no longer had the code, so they were left.' })}`;
      // The new code goes in the codebook pane, and the moved codings in the reader.
      await Promise.all([refreshCodes(), reloadCodings()]);
      bumpData();
      announce(said);
    } catch (e) {
      const said = toApiError(e).message;
      setProblem(said);
      announce(said, 'assertive');
    } finally {
      setBusy(false);
    }
  };

  if (group.made !== null) {
    return (
      <div className="ai-split-proposal" data-testid="ai-split-proposal">
        <h5 className="bk-h4 ai-split-h">{group.name}</h5>
        <p data-testid="ai-split-made">
          {madeName !== null && madeName !== group.name ? t('Made as {name} under {code}.', { name: madeName, code: check.code_name }) : t('Made under {code}.', { code: check.code_name })}{' '}
          <Button className="bk-link" onPress={() => { selectCode(group.made!); goTo('codebook'); }}>{t('Open it in the codebook')}</Button>
        </p>
      </div>
    );
  }
  return (
    <div className="ai-split-proposal" data-testid="ai-split-proposal" role="group" aria-labelledby={`${id}-h`}>
      <h5 id={`${id}-h`} className="bk-h4 ai-split-h">{group.name}</h5>
      <div className="field">
        <label htmlFor={`${id}-name`}>{t('Name')}</label>
        <input id={`${id}-name`} type="text" value={name} onChange={(e) => setName(e.target.value)} autoComplete="off" disabled={props.disabled} data-testid="ai-split-name" />
      </div>
      <div className="field">
        <label htmlFor={`${id}-def`}>{t('Definition')}</label>
        <textarea id={`${id}-def`} rows={2} value={definition} onChange={(e) => setDefinition(e.target.value)} disabled={props.disabled} />
      </div>
      <fieldset className="field">
        <legend>{t('Passages to move to it')}</legend>
        <ul className="ai-split-passages">
          {group.items.map((item) => {
            const p = byItem.get(item);
            if (!p) return null;
            return (
              <li key={item}>
                {p.coded ? (
                  <Checkbox isSelected={ticked.has(item)} onChange={(on) => setTicked((s) => { const n = new Set(s); if (on) n.add(item); else n.delete(item); return n; })} isDisabled={props.disabled} className="check" aria-label={t('Move {item}: {what}', { item, what: p.words })} data-testid="ai-split-tick">
                    <Box />
                  </Checkbox>
                ) : null}
                <div>
                  <Passage p={p} />
                  {!p.coded ? <p className="muted">{p.moved_to.length > 0 ? t('Already moved to {codes}.', { codes: p.moved_to.join(', ') }) : t('No longer coded with {code}.', { code: check.code_name })}</p> : null}
                </div>
              </li>
            );
          })}
        </ul>
      </fieldset>
      <div className="actions">
        <Button className="primary" onPress={() => void make()} isDisabled={props.disabled || busy || chosen.length === 0 || name.trim() === ''} data-testid="ai-split-make">
          {busy ? t('Making…') : tn(chosen.length, { one: 'Make {name} and move {count} passage', other: 'Make {name} and move {count} passages' }, { name: name.trim() || group.name })}
        </Button>
      </div>
      {problem ? <Notice>{problem}</Notice> : null}
    </div>
  );
}
