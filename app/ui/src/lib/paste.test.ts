import assert from 'node:assert/strict';
import test from 'node:test';
import { parseCells, planPaste } from './paste';

test('a block copied from a spreadsheet is read as rows of cells, quotes and all', () => {
  assert.deepEqual(parseCells('1\t2\r\n3\t4\r\n'), [['1', '2'], ['3', '4']], 'the last line break is not a row');
  assert.deepEqual(parseCells('one'), [['one']]);
  assert.deepEqual(parseCells('a\t\tc\n'), [['a', '', 'c']], 'an empty cell is kept');
  assert.deepEqual(parseCells('"two\nlines"\t"say ""hi"""\nx\ty'), [['two\nlines', 'say "hi"'], ['x', 'y']], 'a quoted cell may hold a line break and quotes');
  assert.deepEqual(parseCells('5" tall\tx'), [['5" tall', 'x']], 'a quote inside a cell is just a quote');
  assert.deepEqual(parseCells('\n'), [['']], 'a single empty line is one empty cell');
  assert.deepEqual(parseCells(''), []);
});

const data = {
  cases: [{ id: 11, name: 'A' }, { id: 12, name: 'B' }, { id: 13, name: 'C' }],
  variables: ['Score', 'Group', 'Age'].map((name, id) => ({ id, name, level: 'nominal' as const, value_labels: {}, missing_codes: [], derived: null })),
};

test('a block is placed from the cell the person is on, and an empty cell clears the value', () => {
  const plan = planPaste([['40', 'B'], ['', 'C']], data, 1, 0);
  assert.equal(plan.ok, true);
  if (!plan.ok) return;
  assert.deepEqual(plan.cells, [
    { variable: 'Score', case_id: 12, value: '40' },
    { variable: 'Group', case_id: 12, value: 'B' },
    { variable: 'Score', case_id: 13, value: null },
    { variable: 'Group', case_id: 13, value: 'C' },
  ]);
  assert.equal(plan.headerLeftOut, false);
});

test('a heading row of the variables it lands on is left out, and a short row gives only its cells', () => {
  const plan = planPaste([['group', 'AGE'], ['B'], ['C', ' 30 ']], data, 0, 1);
  assert.equal(plan.ok && plan.headerLeftOut, true);
  if (!plan.ok) return;
  assert.deepEqual(plan.cells, [
    { variable: 'Group', case_id: 11, value: 'B' },
    { variable: 'Group', case_id: 12, value: 'C' },
    { variable: 'Age', case_id: 12, value: '30' },
  ]);
  assert.equal(planPaste([['Group'], ['x']], data, 0, 0).ok && (planPaste([['Group'], ['x']], data, 0, 0) as { headerLeftOut: boolean }).headerLeftOut, false, 'only the names of the columns it lands on');
});

test('a block that runs past the last case or variable is refused whole, and so is an empty one', () => {
  assert.deepEqual(planPaste([['1'], ['2']], data, 2, 0), { ok: false, why: 'too-big', rows: 2, columns: 1, roomRows: 1, roomColumns: 3 });
  assert.deepEqual(planPaste([['1', '2']], data, 0, 2), { ok: false, why: 'too-big', rows: 1, columns: 2, roomRows: 3, roomColumns: 1 });
  assert.deepEqual(planPaste([], data, 0, 0), { ok: false, why: 'empty' });
  assert.deepEqual(planPaste([['Score', 'Group']], data, 0, 0).ok, true, 'a single row of names is pasted as values: there is nothing under it');
});
