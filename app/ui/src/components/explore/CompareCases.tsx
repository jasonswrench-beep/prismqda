// Cases side by side: the passages two or three cases have for the same codes, one column for each case, so they can be read against each other.

import { useEffect, useMemo, useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { goExplore, openAt, setExploreMatrix } from '../../state/actions';
import { useApp } from '../../state/app';
import type { SegmentRow } from '../../types';
import { Notice } from '../common';
import { SegmentQuote } from '../SegmentQuote';
import { Tick } from '../Tick';
import { CheckPicker, codeChoices } from './shared';
import { compareText, t, tn } from '../../i18n';

/** How many passages of one code in one case are shown until the rest are asked for. */
const FIRST = 3;

export function CompareCases() {
  const cases = useApp((s) => s.cases);
  const codes = useApp((s) => s.codes);
  const version = useApp((s) => s.dataVersion);
  const working = useApp((s) => s.workingSet);
  const [chosen, setChosen] = useState<string[]>(['', '', '']);
  const [codeIds, setCodeIds] = useState<number[]>([]);
  const [both, setBoth] = useState(false);
  const [rows, setRows] = useState<Map<number, SegmentRow[]> | null>(null);
  const [cut, setCut] = useState(false);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const choices = useMemo(() => codeChoices(codes), [codes]);
  const sorted = useMemo(() => [...cases].sort((a, b) => compareText(a.name, b.name)), [cases]);
  const picked = chosen.filter((c, i) => c !== '' && chosen.indexOf(c) === i && cases.some((x) => x.id === Number(c))).map(Number);
  const key = JSON.stringify([picked, codeIds, working]);

  useEffect(() => {
    let live = true;
    if (picked.length < 2) {
      setRows(null);
      return;
    }
    Promise.all(picked.map((id) => call('segments.list', { case_ids: [id], ...(codeIds.length > 0 ? { code_ids: codeIds } : {}), limit: 2000, workingSet: true })))
      .then((all) => {
        if (!live) return;
        setRows(new Map(picked.map((id, i) => [id, all[i].segments])));
        setCut(all.some((r) => r.truncated));
        setError(null);
      })
      .catch((e) => live && setError(toApiError(e).message));
    return () => {
      live = false;
    };
    // `key` holds the cases, the codes, and the working set.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, version]);

  // One block for each code that has a passage in any of the cases, in the order of the codebook.
  const blocks = useMemo(() => {
    if (!rows) return [];
    const order = choices.map((c) => c.id);
    const used = new Set([...rows.values()].flat().map((s) => s.code_id));
    return [...used]
      .sort((a, b) => order.indexOf(a) - order.indexOf(b))
      .map((id) => ({ id, name: codes.find((c) => c.id === id)?.name ?? '', color: codes.find((c) => c.id === id)?.color ?? '#808080', cells: picked.map((c) => (rows.get(c) ?? []).filter((s) => s.code_id === id)) }))
      .filter((b) => !both || b.cells.every((c) => c.length > 0));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, choices, codes, both]);
  const nameOf = (id: number) => cases.find((c) => c.id === id)?.name ?? '';

  return (
    <div data-testid="compare-tool">
      <p className="help">{t('Put two or three cases next to each other and read what each has under the same code. For the numbers of every case at once, use the Code Matrix.')}</p>
      {error ? <Notice>{error}</Notice> : null}
      {cases.length < 2 ? (
        <p className="help" data-testid="compare-few">{t('There must be at least two cases to compare. Cases are made on the Cases page or when a file is imported.')}</p>
      ) : (
        <section className="ex-explore-controls" aria-label={t('Cases to compare')}>
          {[t('First case'), t('Second case'), t('Third case (not needed)')].map((label, i) => (
            <div className="field" key={i}>
              <label htmlFor={`cc-${i}`}>{label}</label>
              <select id={`cc-${i}`} value={chosen[i]} onChange={(e) => setChosen(chosen.map((c, j) => (j === i ? e.target.value : c)))} data-testid={`compare-case-${i + 1}`}>
                <option value="">{t('Choose a case')}</option>
                {sorted.map((c) => (
                  <option key={c.id} value={c.id} disabled={chosen.some((x, j) => j !== i && x === String(c.id))}>{c.name}</option>
                ))}
              </select>
            </div>
          ))}
          <div className="field">
            <span className="ex-field-label">{t('Codes')}</span>
            <CheckPicker noun="codes" label={t('Codes to compare')} choices={choices} value={codeIds} onChange={setCodeIds} none={t('All codes in use')} testId="compare-codes" />
          </div>
          <Tick isSelected={both} onChange={setBoth} testId="compare-both">{t('Only the codes every case has')}</Tick>
        </section>
      )}
      {cases.length >= 2 && picked.length < 2 ? <p className="help">{t('Choose two cases to begin.')}</p> : null}
      {rows && blocks.length === 0 ? <p className="help" data-testid="compare-empty">{both ? t('There is no code that every one of these cases has.') : t('These cases have no coded passage for these codes.')}</p> : null}
      {cut ? <p className="muted">{t('Only the first 2,000 passages of a case are read; choose some codes to see the rest.')}</p> : null}
      {rows && blocks.length > 0 ? (
        <div className="cc-table-wrap" tabIndex={-1}>
          <table className="cc-table" data-testid="compare-table">
            <caption>{t('The passages of {cases}, code by code', { cases: picked.map(nameOf).join(' · ') })}</caption>
            <thead>
              <tr>
                <th scope="col">{t('Code')}</th>
                {picked.map((id) => (
                  <th scope="col" key={id}>{nameOf(id)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {blocks.map((b) => (
                <tr key={b.id}>
                  <th scope="row">
                    <span className="code-dot" aria-hidden="true" style={{ ['--swatch-color' as string]: b.color }} />
                    {b.name}
                  </th>
                  {b.cells.map((cell, i) => {
                    const at = `${b.id}:${picked[i]}`;
                    const all = open.has(at);
                    return (
                      <td key={picked[i]}>
                        {cell.length === 0 ? <span className="muted">{t('No passage')}</span> : null}
                        {(all ? cell : cell.slice(0, FIRST)).map((s) => (
                          <div key={s.coding_id} className="cc-passage">
                            <SegmentQuote text={s.text} sourceId={s.source_id} region={s.region} page={s.page} max={all ? undefined : 400} />
                            <p className="muted">
                              {s.source_name}{' '}
                              <Button className="bk-link" onPress={() => void openAt(s.source_id, s.start, s.end, s.coding_id)} aria-label={t('Open this passage in {name}', { name: s.source_name })}>{t('Open')}</Button>
                            </p>
                          </div>
                        ))}
                        {cell.length > FIRST || cell.some((s) => s.text.trim().length > 400) ? (
                          <Button className="bk-link" aria-expanded={all} onPress={() => setOpen((was) => { const next = new Set(was); if (all) next.delete(at); else next.add(at); return next; })} data-testid="compare-more">
                            {all ? t('Show less') : cell.length > FIRST ? tn(cell.length, { one: 'Show {count} whole passage', other: 'Show all {count} passages whole' }) : t('Show the whole text')}
                          </Button>
                        ) : null}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
      <p className="actions">
        <Button
          onPress={() => {
            setExploreMatrix({ rowKind: 'cases' });
            goExplore('matrix');
          }}
          data-testid="compare-matrix"
        >{t('See the numbers in the Code Matrix')}</Button>
      </p>
    </div>
  );
}
