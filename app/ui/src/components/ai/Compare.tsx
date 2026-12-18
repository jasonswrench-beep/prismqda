// Several models' answers to one packet, side by side (decision 209). The person decides each coding once, in the words of whichever answer
// they choose. How many models suggested a coding is kept back until it is decided, so that agreement between models does not stand in for
// the person's own reading; a switch shows it. Nothing is accepted because models agree.

import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Checkbox } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { compareFilter, isPacketWithCodings, pickComparison, rowStatus, shareOf, splitAt, wordings, type CompareFilter } from '../../lib/ai';
import { describeOutcome, snippet, type DecisionNote } from '../../lib/autocode';
import { formatWhen } from '../../lib/eventWording';
import { addAnswer, decideCompared, goAi, openAt, setAi, undoLast } from '../../state/actions';
import { announce } from '../../state/announce';
import { useApp } from '../../state/app';
import type { AiComparison, AiRunRow, ComparedRow } from '../../types';
import { Notice } from '../common';
import { useRowFocus } from '../rowFocus';
import { Box } from './shared';
import { num, t, tn } from '../../i18n';

const PAGE = 50;

export function AiCompare(props: { runs: AiRunRow[] | null }) {
  const chosen = useApp((s) => s.ai.comparePacket);
  const showAgreement = useApp((s) => s.ai.showAgreement);
  const version = useApp((s) => s.dataVersion);
  const codes = useApp((s) => s.codes);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const [data, setData] = useState<AiComparison | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<CompareFilter>('pending');
  const [shown, setShown] = useState(PAGE);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<DecisionNote | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const focus = useRowFocus(data, busy, '[data-compare-row]', headingRef);

  const packets = useMemo(() => (props.runs ?? []).filter((r) => isPacketWithCodings(r) && r.answered && r.answer_of == null), [props.runs]);
  const packetId = pickComparison(props.runs ?? [], chosen);

  useEffect(() => {
    setShown(PAGE);
    setResult(null);
  }, [packetId]);

  useEffect(() => {
    if (packetId === null) {
      setData(null);
      return;
    }
    let live = true;
    call('ai.compare', { run_id: packetId })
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

  if (props.runs !== null && packets.length === 0) {
    return (
      <div data-testid="ai-compare">
        <p className="help" data-testid="ai-compare-empty">{t('Nothing can be compared yet. Build a packet, take the same text to two or more models, and paste each answer back. The answers are then shown here side by side.')}</p>
        <Button onPress={() => goAi('packet')}>{t('Go to Prompt packet')}</Button>
      </div>
    );
  }
  if (error) return <Notice>{error}</Notice>;
  if (!data) return <p className="muted" role="status">{t('Loading the answers…')}</p>;

  const waiting = data.rows.filter((r) => r.status === 'pending').length;
  const open = showAgreement || waiting === 0;
  const effective: CompareFilter = !open && (filter === 'every' || filter === 'some') ? 'pending' : filter;
  const rows = data.rows.filter((r) => compareFilter(r, effective, data.answers.length));
  const label = (id: number) => data.answers.find((a) => a.run_id === id)?.label ?? '';

  const decide = async (row: ComparedRow, accept: number | null, at: number) => {
    setBusy(true);
    // A row that stays on the list keeps its place; one that leaves it hands the focus to the row that takes its place.
    focus.expect(at);
    const r = await decideCompared(data.packet_id, row, accept);
    setBusy(false);
    if (!r) {
      focus.arrived();
      return;
    }
    const d = describeOutcome(r);
    setResult(d);
    announce([d.text, ...d.problems].join(' '), r.failed.length > 0 ? 'assertive' : 'polite');
  };
  const undo = async () => {
    setResult(null);
    setBusy(true);
    // The Undo button goes away with its message, so the focus goes back to where the decision was made.
    focus.expect();
    if (!(await undoLast())) focus.arrived();
    setBusy(false);
  };

  return (
    <div data-testid="ai-compare">
      <section className="ac-card" aria-labelledby="h-ai-compare">
        <h3 id="h-ai-compare" className="bk-h3">{t('The answers')}</h3>
        {packets.length > 1 ? (
          <div className="field">
            <label htmlFor="ai-compare-packet">{t('Packet')}</label>
            <select id="ai-compare-packet" value={String(data.packet_id)} onChange={(e) => setAi({ comparePacket: Number(e.target.value) })}>
              {packets.map((p) => {
                const n = 1 + (props.runs ?? []).filter((r) => r.answer_of === p.id).length;
                return (
                  <option key={p.id} value={p.id}>
                    {t('Packet {id}, built {when}, {answers}', { id: p.id, when: formatWhen(p.created_at), answers: tn(n, { one: '{count} answer', other: '{count} answers' }) })}
                  </option>
                );
              })}
            </select>
          </div>
        ) : null}
        {data.answers.length < 2 ? (
          <p className="ai-reassure" data-testid="ai-compare-one">{t('This packet has one answer. Take the same text to another model and add its answer to see how the two compare.')}</p>
        ) : null}
        <div className="ai-table-scroll">
          <table className="ai-table" data-testid="ai-compare-models">
            <caption>{t('What each model suggested, and what you decided')}</caption>
            <thead>
              <tr>
                <th scope="col">{t('Model')}</th>
                <th scope="col">{t('Codings suggested')}</th>
                <th scope="col">{t('Refused by the check')}</th>
                <th scope="col">{t('You accepted')}</th>
                <th scope="col">{t('You rejected')}</th>
                <th scope="col">{t('You accepted, but it did not suggest')}</th>
              </tr>
            </thead>
            <tbody>
              {data.answers.map((a) => (
                <tr key={a.run_id}>
                  <th scope="row">{a.label}</th>
                  <td>{num(a.suggested)}</td>
                  <td>{num(a.checker_rejected)}</td>
                  <td>{num(a.kept)}</td>
                  <td>{num(a.turned_down)}</td>
                  <td>{num(a.missed)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {data.answers.length > 1 ? (
          <>
            <Checkbox isSelected={open} onChange={(on) => setAi({ showAgreement: on })} isDisabled={waiting === 0} className="check" data-testid="ai-show-agreement">
              <Box />{t('Show which models suggested each coding before I decide')}</Checkbox>
            <p className="help">{t('This is off so that you judge each suggestion on its own words. Models often make the same mistake, so their agreement is not evidence that a coding is right.')}</p>
            {open ? (
              <div className="ai-table-scroll">
                <table className="ai-table" data-testid="ai-compare-pairs">
                  <caption>{t('How the models compare: the same code on the same passage, whatever words were quoted')}</caption>
                  <thead>
                    <tr>
                      <th scope="col">{t('Models')}</th>
                      <th scope="col">{t('Both')}</th>
                      <th scope="col">{t('Only the first')}</th>
                      <th scope="col">{t('Only the second')}</th>
                      <th scope="col">{t('Both, as a share of either')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.pairs.map((p) => (
                      <tr key={`${p.a}-${p.b}`}>
                        <th scope="row">{t('{a} and {b}', { a: label(p.a), b: label(p.b) })}</th>
                        <td>{num(p.both)}</td>
                        <td>{num(p.only_a)}</td>
                        <td>{num(p.only_b)}</td>
                        <td>{shareOf(p)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : null}
          </>
        ) : null}
        <div className="actions">
          {data.room > 0 ? <Button onPress={() => void addAnswer(data.packet_id)} isDisabled={readOnly} data-testid="ai-compare-add">{t('Add another model’s answer')}</Button> : <p className="muted">{t('This packet has as many answers as it can take.')}</p>}
        </div>
      </section>

      <h3 className="bk-h3" tabIndex={-1} ref={headingRef}>{t('Suggested codings')}</h3>
      <div className="field">
        <label htmlFor="ai-compare-filter">{t('Show')}</label>
        <select id="ai-compare-filter" value={effective} onChange={(e) => { setFilter(e.target.value as CompareFilter); setShown(PAGE); }}>
          <option value="pending">{t('Waiting for your decision')}</option>
          <option value="all">{t('All of them')}</option>
          {open && data.answers.length > 1 ? <option value="every">{t('Suggested by every model')}</option> : null}
          {open && data.answers.length > 1 ? <option value="some">{t('Suggested by some models only')}</option> : null}
        </select>
      </div>
      {result ? (
        <div className="ac-result" role="status" data-testid="ai-compare-result">
          <p>{result.text}</p>
          {result.problems.map((p) => <p key={p}>{p}</p>)}
          <div className="actions">
            {result.canUndo ? <Button onPress={() => void undo()} isDisabled={busy || readOnly} data-testid="ai-compare-undo">{t('Undo')}</Button> : null}
            <Button onPress={() => setResult(null)}>{t('Dismiss')}</Button>
          </div>
        </div>
      ) : null}
      {rows.length === 0 ? (
        <p className="help" data-testid="ai-compare-none">{effective === 'pending' ? t('Nothing is waiting here.') : t('There are no suggestions here.')}</p>
      ) : (
        <>
          <p className="muted">{t('Showing {shown} of {count}.', { shown: num(Math.min(shown, rows.length)), count: num(rows.length) })}</p>
          <ol className="ac-list" aria-label={t('Suggested codings')}>
            {rows.slice(0, shown).map((row, i) => (
              <li key={`${row.passage}-${row.code_id}`} className={`ac-row ${row.status}`} data-compare-row data-testid="ai-compare-row">
                <Row
                  row={row}
                  several={data.answers.length > 1}
                  color={codes.find((c) => c.id === row.code_id)?.color ?? '#808080'}
                  label={label}
                  open={showAgreement || row.status !== 'pending'}
                  total={data.answers.length}
                  busy={busy || readOnly}
                  onDecide={(accept) => void decide(row, accept, i)}
                />
              </li>
            ))}
          </ol>
          {rows.length > shown ? <Button onPress={() => setShown(shown + PAGE)}>{t('Show {PAGE} more', { PAGE })}</Button> : null}
        </>
      )}
    </div>
  );
}

function Row(props: { row: ComparedRow; several: boolean; color: string; label: (run: number) => string; open: boolean; total: number; busy: boolean; onDecide: (accept: number | null) => void }) {
  const { row } = props;
  const pending = row.status === 'pending';
  const said = wordings(row);
  return (
    <>
      <div className="ac-row-head">
        <span className="ac-chip">
          <span className="code-dot" aria-hidden="true" style={{ ['--swatch-color' as string]: props.color }} />
          {row.code_name}
        </span>
        {!pending ? <span className={`ac-status ${row.status}`}>{rowStatus(row.status)}</span> : null}
        {props.open && props.several ? (
          <span className="ac-status" data-testid="ai-compare-count">{t('Suggested by {n} of {total} models', { n: num(new Set(row.voices.map((v) => v.run_id)).size), total: num(props.total) })}</span>
        ) : null}
      </div>
      {said.map((w) => {
        const cut = splitAt(row.text, w.quote);
        const what = snippet(w.quote || row.text);
        return (
          <div key={w.key} className="ai-wording" data-testid="ai-wording">
            <p className="ac-passage">
              {cut.before}
              <span className="visually-hidden">[{t('suggested words:')} </span>
              <mark className="ac-words">{cut.words}</mark>
              <span className="visually-hidden">]</span>
              {cut.after}
            </p>
            <ul className="ai-reasons" aria-label={t('Why')}>
              {w.voices.map((v) => (
                <li key={v.run_id}>
                  {props.open && props.several ? <strong>{props.label(v.run_id)}: </strong> : null}
                  {v.reason || t('No reason was given.')}
                </li>
              ))}
            </ul>
            {pending && w.accept !== null ? (
              <Button className="primary" onPress={() => props.onDecide(w.accept)} isDisabled={props.busy} aria-label={t('Accept {code} for: {what}', { code: row.code_name, what })} data-testid="ai-compare-accept">
                {said.length > 1 ? t('Accept with these words') : t('Accept')}
              </Button>
            ) : null}
          </div>
        );
      })}
      <div className="actions ac-actions">
        {pending ? (
          <Button onPress={() => props.onDecide(null)} isDisabled={props.busy} aria-label={t('Reject {code} for: {what}', { code: row.code_name, what: snippet(row.text) })} data-testid="ai-compare-reject">{t('Reject')}</Button>
        ) : null}
        {row.place ? (
          <Button onPress={() => void openAt(row.place![0], row.place![1], row.place![2])} aria-label={t('Open {source_name} at the suggestion: {what}', { source_name: row.source_name, what: snippet(row.text) })}>{t('Open at source')}</Button>
        ) : null}
        <span className="muted">{row.source_name ? t('{source}, passage {passage}', { source: row.source_name, passage: row.passage }) : t('Passage {passage}', { passage: row.passage })}</span>
      </div>
    </>
  );
}
