// Pasting a block of cells into the data view (idea 8 of docs/planning/AI-AND-TEXT-IDEAS.md): the text a spreadsheet puts on the clipboard is
// read as rows and cells, and placed from the cell the person is on. What it would change is shown, and saved only when the person says so.

import type { CaseData } from '../types';

/**
 * The rows and cells of text copied from a spreadsheet: cells are split by tabs and rows by line breaks, and a cell in double quotes may hold
 * tabs, line breaks and doubled quotes (as Excel and LibreOffice write a cell with a line break in it). The line break after the last row is
 * not a row of its own.
 */
export function parseCells(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let quoted = false;
  let atStart = true;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quoted) {
      if (ch === '"' && text[i + 1] === '"') {
        cell += '"';
        i++;
      } else if (ch === '"') {
        quoted = false;
      } else {
        cell += ch;
      }
      continue;
    }
    if (ch === '"' && atStart) {
      quoted = true;
      atStart = false;
    } else if (ch === '\t') {
      row.push(cell);
      cell = '';
      atStart = true;
    } else if (ch === '\r' || ch === '\n') {
      if (ch === '\r' && text[i + 1] === '\n') i++;
      row.push(cell);
      rows.push(row);
      row = [];
      cell = '';
      atStart = true;
    } else {
      cell += ch;
      atStart = false;
    }
  }
  if (cell !== '' || row.length > 0 || quoted) {
    row.push(cell);
    rows.push(row);
  }
  return rows;
}

/** One cell to send to the engine. */
export interface PlannedCell {
  variable: string;
  case_id: number;
  value: string | null;
}

/** Where a block goes and what it holds. */
export type PastePlan =
  | { ok: true; cells: PlannedCell[]; rows: number; columns: number; headerLeftOut: boolean }
  | { ok: false; why: 'empty' }
  | { ok: false; why: 'too-big'; rows: number; columns: number; roomRows: number; roomColumns: number };

/**
 * Places a block from a cell of the data view, in the order the view shows the cases. A first row that is the names of the variables it would
 * land on is left out (a person often copies the heading row too). A short row gives only the cells it has; an empty cell clears the value.
 * A block that would run past the last case or the last variable is refused whole, so nothing lands somewhere the person did not see.
 */
export function planPaste(block: string[][], data: Pick<CaseData, 'cases' | 'variables'>, row: number, column: number): PastePlan {
  let body = block;
  const names = data.variables.slice(column).map((v) => v.name.trim().toLowerCase());
  const first = block[0] ?? [];
  const headerLeftOut = block.length > 1 && first.length > 0 && first.every((x, j) => x.trim().toLowerCase() === names[j]);
  if (headerLeftOut) body = block.slice(1);
  const columns = body.reduce((n, r) => Math.max(n, r.length), 0);
  if (body.length === 0 || columns === 0) return { ok: false, why: 'empty' };
  const roomRows = data.cases.length - row;
  const roomColumns = data.variables.length - column;
  if (body.length > roomRows || columns > roomColumns) return { ok: false, why: 'too-big', rows: body.length, columns, roomRows, roomColumns };
  const cells: PlannedCell[] = [];
  body.forEach((r, i) =>
    r.forEach((x, j) => {
      const v = x.trim();
      cells.push({ variable: data.variables[column + j].name, case_id: data.cases[row + i].id, value: v === '' ? null : v });
    }),
  );
  return { ok: true, cells, rows: body.length, columns, headerLeftOut };
}
