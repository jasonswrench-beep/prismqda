// A check of the codebook (decision 214): a packet holds the codes and what the codebook says about them, never a passage unless the
// person ticks for examples, and a model names codes that overlap, are too thin to apply, leave room past their limits, or are unclear.
// What rules find without a model comes first. A finding changes nothing: a suggested wording sits beside the present one, and the person
// opens the code and writes what they want, so the codebook's history says who wrote it.

import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Checkbox } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { codebookArgs, codebookOutcomeSentences, codebookSentences, gapLabel, MAX_ANSWERS, problemLabel, refusedFindingLine } from '../../lib/ai';
import { formatWhen } from '../../lib/eventWording';
import { buildCodebookPacket, goTo, selectCode, sendCodebookAnswer, setAi, setAiCodebook, setFindingAside } from '../../state/actions';
import { announce } from '../../state/announce';
import { useApp } from '../../state/app';
import type { AiRunRow, CheckAnswer, CheckedCode, CheckFinding, CodebookCheck, CodebookGap } from '../../types';
import { Notice } from '../common';
import { codeChoices } from '../explore/shared';
import { NamesNotice } from '../NamesNotice';
import { AnswerForm, Box, PacketText } from './shared';
import { t, tn } from '../../i18n';

function openCode(id: number): void {
  selectCode(id);
  goTo('codebook');
}

export function AiCodebook(props: { mode: 'packet' | 'off'; runs: AiRunRow[] | null }) {
  const state = useApp((s) => s.ai.codebook);
  const codes = useApp((s) => s.codes);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { setup, packet, outcome } = state;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);
  const off = props.mode === 'off';

  // A branch is a code with codes under it.
  const branches = useMemo(() => {
    const parents = new Set(codes.filter((c) => c.status === 'active' && c.parent_id !== null).map((c) => c.parent_id));
    return codeChoices(codes).filter((c) => parents.has(c.id));
  }, [codes]);

  const build = async () => {
    setError(null);
    setBusy('building');
    const r = await buildCodebookPacket(codebookArgs(setup));
    setBusy(null);
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiCodebook({ packet: r.packet, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: codebookSentences(r.packet).join(' ') }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendCodebookAnswer(packet.run_id, state.model, state.answer, state.another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiCodebook({ outcome: r.outcome, open: r.outcome.packet_id });
    announce(codebookOutcomeSentences(r.outcome).join(' '));
  };

  const answered = (props.runs ?? []).filter((r) => r.task === 'check_codebook' && r.answered && r.answer_of == null);
  const openId = state.open !== null && answered.some((r) => r.id === state.open) ? state.open : (answered[0]?.id ?? null);

  return (
    <div data-testid="ai-codebook-tab">
      <section className="ac-card" aria-labelledby="h-ai-codebook-choose">
        <h3 id="h-ai-codebook-choose" className="bk-h3">{t('Check the codebook')}</h3>
        <p className="help">{t('The packet holds your codes and what the codebook says about each: the definition, when to use it, and when not. A model is asked for codes that overlap, definitions too thin for another coder to apply the same way, limits that leave room, and codes that are unclear. A finding changes nothing: you open the code and write what you want.')}</p>
        <div className="field">
          <label htmlFor="ai-codebook-branch">{t('Codes to check')}</label>
          <select id="ai-codebook-branch" value={setup.branch === null ? '' : String(setup.branch)} onChange={(e) => setAiCodebook({ setup: { ...setup, branch: e.target.value === '' ? null : Number(e.target.value) } })} data-testid="ai-codebook-branch">
            <option value="">{t('The whole codebook')}</option>
            {branches.map((c) => <option key={c.id} value={c.id}>{t('{code} and the codes under it', { code: `${'— '.repeat(c.depth ?? 0)}${c.label}` })}</option>)}
          </select>
        </div>
        <div className="field">
          <Checkbox isSelected={setup.examples} onChange={(on) => setAiCodebook({ setup: { ...setup, examples: on } })} className="check" data-testid="ai-codebook-examples">
            <Box />{t('Add up to three short coded passages for each code')}
          </Checkbox>
          <span className="help">{t('They show how a code has been used. Without them, no word of any document is in the packet, so the check can be used where the documents may not leave this computer.')}</span>
        </div>
        <Gaps branch={setup.branch} />
        <div className="actions">
          <Button className="primary" onPress={() => void build()} isDisabled={busy !== null || readOnly || off} data-testid="ai-codebook-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-codebook-packet">
            <h3 id="h-ai-codebook-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <ul className="ac-facts" data-testid="ai-codebook-facts">
              {codebookSentences(packet).map((s) => <li key={s}>{s}</li>)}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai-codebook" />
          </section>
          <section className="ac-card" aria-labelledby="h-ai-codebook-answer" data-testid="ai-codebook-answer-card">
            <h3 id="h-ai-codebook-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-codebook-outcome">
                  {codebookOutcomeSentences(outcome).map((s) => <li key={s}>{s}</li>)}
                </ul>
                <div className="actions">
                  <Button onPress={() => { setAnswerError(null); setAiCodebook({ outcome: null, model: '', answer: '', another: true }); setAi({ focusAnswer: true }); }} isDisabled={readOnly || outcome.answers >= MAX_ANSWERS} data-testid="ai-codebook-another">{t('Add another model’s answer')}</Button>
                </div>
              </>
            ) : (
              <AnswerForm
                idPrefix="ai-codebook"
                help={t('Copy the model’s whole reply, whatever words surround the list. A finding that names a code not in the packet, or a problem other than the four asked for, is refused, and so is one that only repeats what was found without a model.')}
                model={state.model}
                answer={state.answer}
                onChange={setAiCodebook}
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

/** What rules find without a model, for the codes a packet would hold. */
function Gaps(props: { branch: number | null }) {
  const version = useApp((s) => s.dataVersion);
  const [gaps, setGaps] = useState<CodebookGap[] | null>(null);
  useEffect(() => {
    let live = true;
    call('ai.codebook_gaps', props.branch === null ? {} : { parent_id: props.branch })
      .then((r) => live && setGaps(r))
      .catch(() => live && setGaps(null));
    return () => {
      live = false;
    };
  }, [props.branch, version]);
  if (gaps === null) return null;
  return <GapList gaps={gaps} idPrefix="ai-codebook-gaps" />;
}

function GapList(props: { gaps: CodebookGap[]; idPrefix: string }) {
  const undefinedCodes = props.gaps.filter((g) => g.problem === 'no_definition');
  const noLimits = props.gaps.filter((g) => g.problem === 'no_limits');
  const headingId = `h-${props.idPrefix}`;
  return (
    <div className="ai-gaps" data-testid={props.idPrefix}>
      <h4 id={headingId} className="bk-h4">{t('Found without a model')}</h4>
      {props.gaps.length === 0 ? <p className="help">{t('Every code here has a definition and says when not to use it.')}</p> : null}
      {undefinedCodes.length > 0 ? (
        <>
          <p className="help">{tn(undefinedCodes.length, { one: '{count} code has no definition. Write one first: a model cannot judge what is not written.', other: '{count} codes have no definition. Write them first: a model cannot judge what is not written.' })}</p>
          <ul className="ai-gap-list" aria-labelledby={headingId}>
            {undefinedCodes.map((g) => (
              <li key={g.code_id}>
                {gapLabel(g)}{' '}
                <Button className="bk-link" onPress={() => openCode(g.code_id)} aria-label={t('Open the code {name}', { name: g.code_name })}>{t('Open the code')}</Button>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {noLimits.length > 0 ? (
        <details>
          <summary>{tn(noLimits.length, { one: '{count} code says nothing about when not to use it', other: '{count} codes say nothing about when not to use them' })}</summary>
          <ul className="ai-gap-list">
            {noLimits.map((g) => (
              <li key={g.code_id}>
                {g.code_name}{' '}
                <Button className="bk-link" onPress={() => openCode(g.code_id)} aria-label={t('Open the code {name}', { name: g.code_name })}>{t('Open the code')}</Button>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}

function Results(props: { packetId: number; answered: AiRunRow[] }) {
  const { packetId } = props;
  const version = useApp((s) => s.dataVersion);
  const [data, setData] = useState<CodebookCheck | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    call('ai.codebook_check', { run_id: packetId })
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
  if (!data) return <p className="muted" role="status">{t('Loading the findings…')}</p>;
  return (
    <section aria-labelledby="h-ai-codebook-results" data-testid="ai-codebook-results">
      <h3 id="h-ai-codebook-results" className="bk-h3">{data.branch === null ? t('Findings about the codebook') : t('Findings about {code} and the codes under it', { code: data.branch })}</h3>
      {props.answered.length > 1 ? (
        <div className="field">
          <label htmlFor="ai-codebook-open">{t('Packet')}</label>
          <select id="ai-codebook-open" value={String(packetId)} onChange={(e) => setAiCodebook({ open: Number(e.target.value) })}>
            {props.answered.map((p) => <option key={p.id} value={p.id}>{t('Packet {id}, built {when}', { id: p.id, when: formatWhen(p.created_at) })}</option>)}
          </select>
        </div>
      ) : null}
      <p className="muted">
        {data.examples
          ? t('{codes} were checked, with coded passages as examples, built {when}.', { codes: tn(data.codes, { one: '{count} code', other: '{count} codes' }), when: formatWhen(data.built_at) })
          : t('{codes} were checked, with no passage of any document, built {when}.', { codes: tn(data.codes, { one: '{count} code', other: '{count} codes' }), when: formatWhen(data.built_at) })}
      </p>
      {data.gaps.length > 0 ? <section className="ac-card"><GapList gaps={data.gaps} idPrefix="ai-codebook-gaps-now" /></section> : null}
      {data.answers.map((a) => <Answer key={a.run_id} check={data} answer={a} />)}
    </section>
  );
}

function Answer(props: { check: CodebookCheck; answer: CheckAnswer }) {
  const { check, answer } = props;
  const [shown, setShown] = useState<CodebookCheck>(check);
  useEffect(() => setShown(check), [check]);
  const mine = shown.answers.find((a) => a.run_id === answer.run_id) ?? answer;
  const open = mine.findings.filter((f) => !f.set_aside);
  const aside = mine.findings.filter((f) => f.set_aside);
  const headingId = `h-ai-codebook-${answer.run_id}`;
  const toggle = async (f: CheckFinding) => {
    const next = await setFindingAside(check.packet_id, f.key, !f.set_aside);
    if (next) setShown(next);
  };
  return (
    <section className="ac-card" aria-labelledby={headingId} data-testid="ai-codebook-answer">
      <h4 id={headingId} className="bk-h4">{t('Findings by {model}', { model: mine.label })}</h4>
      {mine.findings.length === 0 ? <p className="help">{t('This answer had no finding that passed the check.')}</p> : null}
      {open.length > 0 ? (
        <ul className="ai-findings" aria-label={t('Open findings by {model}', { model: mine.label })}>
          {open.map((f) => <Finding key={f.key} finding={f} onToggle={() => void toggle(f)} />)}
        </ul>
      ) : mine.findings.length > 0 ? <p className="help">{t('Every finding of this answer is set aside.')}</p> : null}
      {aside.length > 0 ? (
        <details>
          <summary>{tn(aside.length, { one: '{count} finding set aside', other: '{count} findings set aside' })}</summary>
          <ul className="ai-findings">
            {aside.map((f) => <Finding key={f.key} finding={f} onToggle={() => void toggle(f)} />)}
          </ul>
        </details>
      ) : null}
      {mine.refused.length > 0 ? (
        <details>
          <summary>{tn(mine.refused.length, { one: '{count} finding the check refused', other: '{count} findings the check refused' })}</summary>
          <ul className="ai-refused">
            {mine.refused.map((r, i) => <li key={i}>{refusedFindingLine(r)}</li>)}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function Finding(props: { finding: CheckFinding; onToggle: () => void }) {
  const { finding: f } = props;
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const names = f.codes.map((c) => c.name).join(', ');
  const one = f.codes.length === 1 ? f.codes[0] : null;
  return (
    <li className="ai-finding" data-testid="ai-codebook-finding" data-problem={f.problem}>
      <p className="ai-point"><strong>{problemLabel(f.problem)}:</strong> {names}</p>
      <p>{f.why}</p>
      <ul className="ai-finding-codes" aria-label={t('The codes it names')}>
        {f.codes.map((c) => <CodeNow key={c.item} code={c} />)}
      </ul>
      {f.suggestion !== '' ? (
        <div className="ai-suggestion">
          <span className="muted">{one ? t('The model suggests, for {name}:', { name: one.name }) : t('The model suggests:')}</span>
          <blockquote className="ac-passage" data-testid="ai-codebook-suggestion">{f.suggestion}</blockquote>
          <span className="help">{t('Nothing is put in for you. Open the code and write what you want.')}</span>
        </div>
      ) : null}
      <div className="actions">
        <Button onPress={props.onToggle} isDisabled={readOnly} data-testid="ai-codebook-aside" aria-label={f.set_aside ? t('Open again: {problem}, {names}', { problem: problemLabel(f.problem), names }) : t('Set aside: {problem}, {names}', { problem: problemLabel(f.problem), names })}>
          {f.set_aside ? t('Open again') : t('Set aside')}
        </Button>
      </div>
    </li>
  );
}

function CodeNow(props: { code: CheckedCode }) {
  const { code: c } = props;
  return (
    <li>
      <span className="ai-code-name">{c.name}</span>
      {c.status !== 'active' ? <span className="muted"> {c.status === 'deleted' ? t('(no longer in the codebook)') : c.status === 'merged' ? t('(merged since)') : t('(retired since)')}</span> : null}
      {c.changed && c.status === 'active' ? <span className="muted" data-testid="ai-codebook-changed"> {t('(changed since the packet was built)')}</span> : null}
      {c.status !== 'deleted' ? (
        <>
          {' '}<Button className="bk-link" onPress={() => openCode(c.code_id)} aria-label={t('Open the code {name}', { name: c.name })}>{t('Open the code')}</Button>
          <span className="ai-code-now">{c.definition.trim() === '' ? t('Now: no definition.') : t('Now: {definition}', { definition: c.definition })}</span>
          {c.exclusion_criteria.trim() !== '' ? <span className="ai-code-now">{t('Do not use it when: {what}', { what: c.exclusion_criteria })}</span> : null}
        </>
      ) : null}
    </li>
  );
}

