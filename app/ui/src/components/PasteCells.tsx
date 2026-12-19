// Pasting a block of cells into the data view (idea 8): the block is placed from the cell the person is on, the engine checks every value
// against its variable, and what would change is shown before anything is saved. A value a variable cannot hold is named with the reason, and
// the paste is saved only without it. The whole paste is one step that one Undo takes back.

import { useEffect, useState } from 'react';
import { Button, Dialog, Heading, Label, Modal, ModalOverlay, TextArea, TextField } from 'react-aria-components';
import { call, toApiError } from '../bridge';
import { engineText } from '../i18n/engine';
import { parseCells, planPaste, type PastePlan, type PlannedCell } from '../lib/paste';
import { announce } from '../state/announce';
import type { CaseData, PasteCheck } from '../types';
import { Notice } from './common';
import { num, t, tn } from '../i18n';

/** How many changed cells are listed; the rest are counted. */
const LISTED = 200;
/** How many refused cells are named. */
const NAMED = 20;

export interface PasteAt {
  /** The row in the order the data view shows the cases. */
  row: number;
  column: number;
  /** What was pasted on a cell, or null when the person opens the box to paste into. */
  text: string | null;
}

export function PasteCellsDialog(props: { data: CaseData; at: PasteAt; onClose: (saved: number) => void }) {
  const { data, at } = props;
  const [text, setText] = useState(at.text ?? '');
  const [given, setGiven] = useState<string | null>(at.text);
  const [check, setCheck] = useState<{ plan: Extract<PastePlan, { ok: true }>; result: PasteCheck } | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const caseName = new Map(data.cases.map((c) => [c.id, c.name]));
  const startCase = data.cases[at.row]?.name ?? '';
  const startVariable = data.variables[at.column]?.name ?? '';

  // A block is placed and checked as soon as it is given: pasted on a cell, or pasted in the box and Check pressed.
  useEffect(() => {
    if (given === null) return;
    let live = true;
    setCheck(null);
    setRefusal(null);
    const plan = planPaste(parseCells(given), data, at.row, at.column);
    if (!plan.ok) {
      const m =
        plan.why === 'empty'
          ? t('There is nothing to paste. Copy some cells in the spreadsheet first.')
          : t('The block is {rows} by {columns}, and from {case}, {variable} there is room for {roomRows} by {roomColumns}. Nothing was pasted. Start from a cell nearer the top or the left, or add the cases or variables first.', {
              rows: tn(plan.rows, { one: '{count} row', other: '{count} rows' }),
              columns: tn(plan.columns, { one: '{count} column', other: '{count} columns' }),
              case: startCase,
              variable: startVariable,
              roomRows: tn(plan.roomRows, { one: '{count} row', other: '{count} rows' }),
              roomColumns: tn(plan.roomColumns, { one: '{count} column', other: '{count} columns' }),
            });
      setRefusal(m);
      announce(m, 'assertive');
      return;
    }
    setBusy(true);
    call('variable.paste', { cells: plan.cells })
      .then((result) => {
        if (!live) return;
        setCheck({ plan, result });
        announce(summary(result));
      })
      .catch((e) => {
        if (!live) return;
        const m = toApiError(e).message;
        setRefusal(m);
        announce(m, 'assertive');
      })
      .finally(() => live && setBusy(false));
    return () => {
      live = false;
    };
    // The data and the place are fixed while the box is open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [given]);

  const save = async (leaveOut: boolean) => {
    if (!check) return;
    const cells: PlannedCell[] = check.plan.cells.filter((_, i) => !leaveOut || check.result.cells[i].problem === null);
    setBusy(true);
    try {
      const r = await call('variable.paste', { cells, apply: true });
      announce(
        r.changed === 0
          ? t('Nothing was changed: every pasted value was already there.')
          : tn(r.changed, { one: 'Pasted {count} value. Undo takes it back.', other: 'Pasted {count} values. Undo takes them all back.' }),
      );
      props.onClose(r.changed);
    } catch (e) {
      const m = toApiError(e).message;
      setRefusal(m);
      announce(m, 'assertive');
      setBusy(false);
    }
  };

  const result = check?.result ?? null;
  const changes = result ? result.cells.filter((c) => c.problem === null && c.before !== c.after) : [];
  const refused = result ? result.cells.filter((c) => c.problem !== null) : [];
  const shownValue = (v: string | null) => (v === null ? t('(empty)') : v);

  return (
    <ModalOverlay isOpen isDismissable={false} onOpenChange={(open) => !open && props.onClose(0)} className="overlay">
      <Modal className="modal ve-paste-modal">
        <Dialog className="dialog" aria-labelledby="paste-title" data-testid="ve-paste-dialog">
          <Heading slot="title" id="paste-title" className="dialog-title">{t('Paste cells')}</Heading>
          <p className="help">
            {t('The block goes in from {case}, {variable}, across and down, in the order the cases are shown. Nothing is saved until you press Save, and Undo takes the whole paste back.', { case: startCase, variable: startVariable })}
          </p>
          {at.text === null ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                setGiven(text);
              }}
              noValidate
            >
              <TextField value={text} onChange={setText} className="field">
                <Label>{t('Cells copied from a spreadsheet')}</Label>
                <TextArea rows={5} className="ve-paste-text" data-testid="ve-paste-text" />
              </TextField>
              <div className="actions">
                <Button type="submit" isDisabled={busy || text.trim() === ''} data-testid="ve-paste-check">{t('Check what would change')}</Button>
              </div>
            </form>
          ) : null}
          {refusal ? <Notice>{engineText(refusal)}</Notice> : null}
          {busy && !result ? <p className="muted" role="status">{t('Checking…')}</p> : null}
          {check && result ? (
            <div data-testid="ve-paste-result">
              <p role="status" data-testid="ve-paste-summary">
                {t('{rows} by {columns}.', { rows: tn(check.plan.rows, { one: '{count} row', other: '{count} rows' }), columns: tn(check.plan.columns, { one: '{count} column', other: '{count} columns' }) })} {summary(result)}
                {check.plan.headerLeftOut ? ` ${t('The first row is the names of the variables, so it was left out.')}` : ''}
              </p>
              {refused.length > 0 ? (
                <Notice kind="warning">
                  <span data-testid="ve-paste-refused">
                    {tn(refused.length, { one: '{count} value cannot go where it would land:', other: '{count} values cannot go where they would land:' })}
                  </span>
                  <ul className="ve-paste-problems">
                    {refused.slice(0, NAMED).map((c) => (
                      <li key={`${c.variable}-${c.case_id}`}>
                        {t('{case}, {variable}: {problem}', { case: caseName.get(c.case_id) ?? '', variable: c.variable, problem: engineText(c.problem ?? '') })}
                      </li>
                    ))}
                  </ul>
                  {refused.length > NAMED ? <span>{t('and {count} more.', { count: num(refused.length - NAMED) })}</span> : null}
                </Notice>
              ) : null}
              {changes.length > 0 ? (
                <div className="table-wrap ve-paste-wrap" tabIndex={-1}>
                  <table className="data" data-testid="ve-paste-table">
                    <caption>{t('What would change')}</caption>
                    <thead>
                      <tr>
                        <th scope="col">{t('Case')}</th>
                        <th scope="col">{t('Variable')}</th>
                        <th scope="col">{t('Now')}</th>
                        <th scope="col">{t('Pasted')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {changes.slice(0, LISTED).map((c) => (
                        <tr key={`${c.variable}-${c.case_id}`}>
                          <th scope="row">{caseName.get(c.case_id)}</th>
                          <td>{c.variable}</td>
                          <td className={c.before === null ? 'muted' : undefined}>{shownValue(c.before)}</td>
                          <td>
                            {shownValue(c.after)}
                            {c.from_label !== null ? <span className="muted"> {t('(pasted as its label, {label})', { label: c.from_label })}</span> : null}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  {changes.length > LISTED ? <p className="muted">{t('and {count} more.', { count: num(changes.length - LISTED) })}</p> : null}
                </div>
              ) : null}
            </div>
          ) : null}
          <div className="actions">
            {result && result.problems > 0 && result.changed > 0 ? (
              <Button className="primary" onPress={() => void save(true)} isDisabled={busy} data-testid="ve-paste-save-rest">
                {tn(result.changed, { one: 'Leave those out and save the other {count} value', other: 'Leave those out and save the other {count} values' })}
              </Button>
            ) : null}
            {result && result.problems === 0 ? (
              <Button className="primary" onPress={() => void save(false)} isDisabled={busy || result.changed === 0} data-testid="ve-paste-save">
                {result.changed === 0 ? t('Nothing to save') : tn(result.changed, { one: 'Save {count} value', other: 'Save {count} values' })}
              </Button>
            ) : null}
            <Button onPress={() => props.onClose(0)} isDisabled={busy && result !== null} data-testid="ve-paste-cancel">{t('Cancel')}</Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/** How many values change and how many stay as they are. */
function summary(r: PasteCheck): string {
  const same = r.cells.length - r.changed - r.problems;
  const parts = [tn(r.changed, { one: '{count} value would change.', other: '{count} values would change.' })];
  if (same > 0) parts.push(tn(same, { one: '{count} is already there.', other: '{count} are already there.' }));
  if (r.problems > 0) parts.push(tn(r.problems, { one: '{count} cannot be saved.', other: '{count} cannot be saved.' }));
  return parts.join(' ');
}
