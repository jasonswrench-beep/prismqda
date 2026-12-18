// A second look at codings already made (decision 210): a packet holds some coded passages and the codebook, a model says for each coding
// whether it fits what the code means, and the person looks again at the doubtful ones. A judgment never changes a coding.

import { useEffect, useMemo, useRef, useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { MAX_ANSWERS, MAX_LIMIT, itemState, judgmentName, judgmentRank, reviewArgs, reviewFilter, reviewOutcomeSentences, reviewSentences, suggestionLine, type ReviewFilter } from '../../lib/ai';
import { snippet } from '../../lib/autocode';
import { formatWhen } from '../../lib/eventWording';
import { buildReviewPacket, changeReviewedCode, keepReviewed, openAt, removeReviewed, sendReviewAnswer, setAi, setAiReview } from '../../state/actions';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { AiRunRow, CodingReview, ReviewItem } from '../../types';
import { Notice } from '../common';
import { CheckPicker, codeChoices } from '../explore/shared';
import { NamesNotice } from '../NamesNotice';
import { StaleSet } from '../WorkingSet';
import { useRowFocus } from '../rowFocus';
import { AnswerForm, PacketText, ScopeFields } from './shared';
import { num, t, tn } from '../../i18n';

const PAGE = 50;

export function AiReview(props: { mode: 'packet' | 'off'; runs: AiRunRow[] | null }) {
  const review = useApp((s) => s.ai.review);
  const codes = useApp((s) => s.codes);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const { setup, packet, outcome } = review;
  const [busy, setBusy] = useState<'building' | 'sending' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [answerError, setAnswerError] = useState<string | null>(null);
  const packetHeading = useRef<HTMLHeadingElement>(null);
  const off = props.mode === 'off';

  const sendable = useMemo(() => codeChoices(codes).filter((c) => {
    const code = codes.find((x) => x.id === c.id);
    return code !== undefined && code.ai_suggestible !== false && !code.do_not_share;
  }), [codes]);

  const build = async (skip: number) => {
    setError(null);
    const form = reviewArgs({ ...setup, skip });
    const setThen = appStore.get().workingSet;
    if (!('problem' in form)) setBusy('building');
    const r = 'problem' in form ? form : await buildReviewPacket(form.args);
    setBusy(null);
    if ('problem' in r) {
      setError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiReview({ setup: { ...setup, skip }, packet: r.packet, packetSet: setThen, model: '', answer: '', outcome: null, another: false });
    setAnswerError(null);
    announce(t('The packet is built: {value} Nothing has been sent anywhere.', { value: reviewSentences(r.packet)[0] }));
    requestAnimationFrame(() => packetHeading.current?.focus());
  };

  const send = async () => {
    if (!packet) return;
    setAnswerError(null);
    setBusy('sending');
    const r = await sendReviewAnswer(packet.run_id, review.model, review.answer, review.another);
    setBusy(null);
    if ('problem' in r) {
      setAnswerError(r.problem);
      announce(r.problem, 'assertive');
      return;
    }
    setAiReview({ outcome: r.outcome, open: r.outcome.packet_id });
    announce(reviewOutcomeSentences(r.outcome).join(' '));
  };

  const answered = (props.runs ?? []).filter((r) => r.task === 'review_codings' && r.answered && r.answer_of == null);
  const openId = review.open !== null && answered.some((r) => r.id === review.open) ? review.open : (answered[0]?.id ?? null);

  return (
    <div data-testid="ai-review-tab">
      <section className="ac-card" aria-labelledby="h-ai-review-choose">
        <h3 id="h-ai-review-choose" className="bk-h3">{t('Choose which of your codings to check')}</h3>
        <p className="help">{t('The packet holds coded passages, the code each was given, and what the codebook says about that code. A model is asked whether each coding is a match, a mismatch, or questionable. Its opinion changes nothing: you look again and decide.')}</p>
        <ScopeFields value={setup} onChange={(p) => setAiReview({ setup: { ...setup, ...p } })} idPrefix="ai-review" />
        <div className="field">
          <span className="ai-label">{t('Codes to check')}</span>
          <CheckPicker noun="codes" label={t('Codes to check')} choices={sendable} value={setup.codeIds} onChange={(ids) => setAiReview({ setup: { ...setup, codeIds: ids } })} none={t('Every code that may be sent')} testId="ai-review-codes" />
          <span className="help">{t('A model can only compare a coding with what is written, so a code with a definition is checked better than one without.')}</span>
        </div>
        <div className="field">
          <label htmlFor="ai-review-limit">{t('How many codings')}</label>
          <input id="ai-review-limit" type="text" inputMode="numeric" value={setup.limit} onChange={(e) => setAiReview({ setup: { ...setup, limit: e.target.value } })} autoComplete="off" aria-describedby="ai-review-limit-help" />
          <span id="ai-review-limit-help" className="help">{t('From 1 to {MAX_LIMIT}, in the order of your documents. Only your own codings of words are sent.', { MAX_LIMIT })}</span>
        </div>
        <div className="actions">
          <Button className="primary" onPress={() => void build(0)} isDisabled={busy !== null || readOnly || off} data-testid="ai-review-build">
            {busy === 'building' ? t('Building…') : packet ? t('Build a new packet') : t('Build the packet')}
          </Button>
        </div>
        <NamesNotice what="packet" />
        {error ? <Notice>{error}</Notice> : null}
        {readOnly ? <p className="muted">{t('This project is read only, so a packet cannot be built.')}</p> : null}
      </section>

      {packet ? (
        <>
          <section className="ac-card" aria-labelledby="h-ai-review-packet">
            <h3 id="h-ai-review-packet" className="bk-h3" tabIndex={-1} ref={packetHeading}>{t('The packet')}</h3>
            <StaleSet since={review.packetSet} what="packet" />
            <ul className="ac-facts" data-testid="ai-review-facts">
              {reviewSentences(packet).map((s) => <li key={s}>{s}</li>)}
            </ul>
            <PacketText key={packet.run_id} prompt={packet.prompt} idPrefix="ai-review">
              {packet.more_after > 0 ? (
                <Button onPress={() => void build(packet.next_skip)} isDisabled={busy !== null || readOnly || off}>{t('Build the next packet ({codings} left)', { codings: tn(packet.more_after, { one: '{count} coding', other: '{count} codings' }) })}</Button>
              ) : null}
            </PacketText>
          </section>
          <section className="ac-card" aria-labelledby="h-ai-review-answer" data-testid="ai-review-answer-card">
            <h3 id="h-ai-review-answer" className="bk-h3">{t('Paste the answer')}</h3>
            {outcome ? (
              <>
                <ul className="ac-facts" data-testid="ai-review-outcome">
                  {reviewOutcomeSentences(outcome).map((s) => <li key={s}>{s}</li>)}
                </ul>
                {outcome.rejected.length > 0 ? (
                  <ul className="ai-refused" aria-label={t('Judgments the check refused')}>
                    {outcome.rejected.map((r) => <li key={r.number}>{suggestionLine(r)}</li>)}
                  </ul>
                ) : null}
                <div className="actions">
                  <Button onPress={() => { setAnswerError(null); setAiReview({ outcome: null, model: '', answer: '', another: true }); setAi({ focusAnswer: true }); }} isDisabled={readOnly || outcome.answers >= MAX_ANSWERS} data-testid="ai-review-another">{t('Add another model’s answer')}</Button>
                </div>
              </>
            ) : (
              <AnswerForm
                idPrefix="ai-review"
                help={t('Copy the model’s whole reply, whatever words surround the list. A judgment of an item that is not in the packet, or one that is not match, mismatch, or questionable, is refused.')}
                model={review.model}
                answer={review.answer}
                onChange={setAiReview}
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
  const [data, setData] = useState<CodingReview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<ReviewFilter>('doubtful');
  const [shown, setShown] = useState(PAGE);
  const [busy, setBusy] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const focus = useRowFocus(data, busy, '[data-review-row]', headingRef);

  useEffect(() => {
    let live = true;
    call('ai.review', { run_id: packetId })
      .then((r) => {
        if (!live) return;
        focus.arrived();
        setData(r);
        setError(null);
      })
      .catch((e) => live && setError(toApiError(e).message));
    return () => {
      live = false;
    };
  }, [packetId, version]);

  if (error) return <Notice>{error}</Notice>;
  if (!data) return <p className="muted" role="status">{t('Loading the answers…')}</p>;
  const label = (id: number) => data.answers.find((a) => a.run_id === id)?.label ?? '';
  const rows = data.items.filter((i) => reviewFilter(i, filter)).sort((a, b) => judgmentRank(a) - judgmentRank(b));
  const act = async (at: number, what: () => Promise<boolean>) => {
    setBusy(true);
    focus.expect(at);
    if (!(await what())) focus.arrived();
    setBusy(false);
  };

  return (
    <section aria-labelledby="h-ai-review-results" data-testid="ai-review-results">
      <h3 id="h-ai-review-results" className="bk-h3" tabIndex={-1} ref={headingRef}>{t('What the models said')}</h3>
      {props.answered.length > 1 ? (
        <div className="field">
          <label htmlFor="ai-review-open">{t('Packet')}</label>
          <select id="ai-review-open" value={String(packetId)} onChange={(e) => { setAiReview({ open: Number(e.target.value) }); setShown(PAGE); }}>
            {props.answered.map((p) => <option key={p.id} value={p.id}>{t('Packet {id}, built {when}', { id: p.id, when: formatWhen(p.created_at) })}</option>)}
          </select>
        </div>
      ) : null}
      <div className="ai-table-scroll">
        <table className="ai-table" data-testid="ai-review-models">
          <caption>{t('The codings of {coder}, as each model judged them', { coder: data.coder_name })}</caption>
          <thead>
            <tr>
              <th scope="col">{t('Model')}</th>
              <th scope="col">{t('Match')}</th>
              <th scope="col">{t('Mismatch')}</th>
              <th scope="col">{t('Questionable')}</th>
              <th scope="col">{t('Not judged')}</th>
            </tr>
          </thead>
          <tbody>
            {data.answers.map((a) => (
              <tr key={a.run_id}>
                <th scope="row">{a.label}</th>
                <td>{num(a.matches)}</td>
                <td>{num(a.mismatches)}</td>
                <td>{num(a.questionable)}</td>
                <td>{num(a.not_judged)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="field">
        <label htmlFor="ai-review-filter">{t('Show')}</label>
        <select id="ai-review-filter" value={filter} onChange={(e) => { setFilter(e.target.value as ReviewFilter); setShown(PAGE); }}>
          <option value="doubtful">{t('Doubted by a model, and not looked at yet')}</option>
          <option value="done">{t('The ones you have dealt with')}</option>
          <option value="all">{t('All of them')}</option>
        </select>
      </div>
      {rows.length === 0 ? (
        <p className="help" data-testid="ai-review-none">{filter === 'doubtful' ? t('No coding that a model doubted is left to look at.') : t('There are no codings here.')}</p>
      ) : (
        <>
          <p className="muted">{t('Showing {shown} of {count}.', { shown: num(Math.min(shown, rows.length)), count: num(rows.length) })}</p>
          <ol className="ac-list" aria-label={t('Codings to look at again')}>
            {rows.slice(0, shown).map((item, i) => (
              <li key={item.item} className="ac-row" data-review-row data-testid="ai-review-row">
                <Item item={item} label={label} busy={busy || props.readOnly} onAct={(what) => void act(i, what)} packetId={packetId} coderId={data.coder_id} />
              </li>
            ))}
          </ol>
          {rows.length > shown ? <Button onPress={() => setShown(shown + PAGE)}>{t('Show {PAGE} more', { PAGE })}</Button> : null}
        </>
      )}
    </section>
  );
}

function Item(props: { item: ReviewItem; label: (run: number) => string; busy: boolean; onAct: (what: () => Promise<boolean>) => void; packetId: number; coderId: number }) {
  const { item, busy } = props;
  const codes = useApp((s) => s.codes);
  const choices = useMemo(() => codeChoices(codes).filter((c) => c.id !== item.code_id), [codes, item.code_id]);
  const [to, setTo] = useState('');
  const what = snippet(item.text);
  const live = item.state === 'open' || item.state === 'kept';
  const selectId = `ai-review-to-${item.item}`;
  return (
    <>
      <div className="ac-row-head">
        <span className="ac-chip">
          <span className="code-dot" aria-hidden="true" style={{ ['--swatch-color' as string]: codes.find((c) => c.id === item.code_id)?.color ?? '#808080' }} />
          {item.code_name}
        </span>
        {item.state !== 'open' ? <span className="ac-status" data-testid="ai-review-state">{itemState(item)}</span> : null}
      </div>
      <p className="ac-passage"><mark className="ac-words">{item.text}</mark></p>
      <ul className="ai-reasons" aria-label={t('What the models said')}>
        {item.voices.map((v) => (
          <li key={v.run_id}>
            <strong>{t('{model}: {judgment}.', { model: props.label(v.run_id), judgment: judgmentName(v.judgment) })}</strong> {v.reason || t('No reason was given.')}
          </li>
        ))}
        {item.voices.length === 0 ? <li>{t('No model judged this coding.')}</li> : null}
      </ul>
      <div className="actions ac-actions">
        {item.state === 'open' ? (
          <Button onPress={() => props.onAct(() => keepReviewed(props.packetId, item.item, true))} isDisabled={busy} aria-label={t('Keep {code} on: {what}', { code: item.code_name, what })} data-testid="ai-review-keep">{t('Keep it')}</Button>
        ) : null}
        {item.state === 'kept' ? (
          <Button onPress={() => props.onAct(() => keepReviewed(props.packetId, item.item, false))} isDisabled={busy} aria-label={t('Look again at {code} on: {what}', { code: item.code_name, what })}>{t('Look at it again')}</Button>
        ) : null}
        {live ? (
          <>
            <label htmlFor={selectId} className="visually-hidden">{t('Change {code} to, on: {what}', { code: item.code_name, what })}</label>
            <select id={selectId} value={to} onChange={(e) => setTo(e.target.value)} disabled={busy} data-testid="ai-review-to">
              <option value="">{t('Change the code to…')}</option>
              {choices.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
            </select>
            <Button onPress={() => props.onAct(() => changeReviewedCode(item, props.coderId, Number(to)))} isDisabled={busy || to === ''} aria-label={t('Change the code on: {what}', { what })} data-testid="ai-review-change">{t('Change')}</Button>
            <Button onPress={() => props.onAct(() => removeReviewed(item))} isDisabled={busy} aria-label={t('Remove {code} from: {what}', { code: item.code_name, what })} data-testid="ai-review-remove">{t('Remove the coding')}</Button>
          </>
        ) : null}
        {item.state !== 'removed' ? (
          <Button onPress={() => void openAt(item.source_id, item.start, item.end, item.coding_id)} aria-label={t('Open {source_name} at: {what}', { source_name: item.source_name, what })}>{t('Open at source')}</Button>
        ) : null}
        <span className="muted">{item.source_name}</span>
      </div>
    </>
  );
}
