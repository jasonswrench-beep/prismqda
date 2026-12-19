import { useEffect, useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { dictionaryCountsSummary, entryList } from '../../lib/textAnalytics';
import { browsePath, cleanTypedPath, nativeDialogsAvailable } from '../../pickFile';
import { goAutoCode, setAutoSetup } from '../../state/actions';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { WorkingSet } from '../../lib/workingSet';
import type { DictCategory, DictCounts, DictImport, Dictionary } from '../../types';
import { Notice } from '../common';
import { StaleSet } from '../WorkingSet';
import { Tick } from '../Tick';
import { num, t, tn } from '../../i18n';

interface Draft {
  id: number | null;
  name: string;
  description: string;
  entries: string;
  ruleOut: string;
}

const EMPTY: Draft = { id: null, name: '', description: '', entries: '', ruleOut: '' };

function draftOf(c: DictCategory): Draft {
  return { id: c.id, name: c.name, description: c.description, entries: c.entries.map((e) => e.entry).join('\n'), ruleOut: c.rule_out.map((e) => e.entry).join('\n') };
}

/**
 * A dictionary of one's own (decisions 223 and 224): categories such as "Money" that gather words, phrases and patterns, kept with the
 * project. The page counts them by document and case, keeps the counts as variables of cases when asked, and hands a category's words to
 * Auto Code as a search. A category is never tied to a code: the person chooses the code in Auto Code and decides each suggestion.
 */
export function DictionaryTab() {
  const cases = useApp((s) => s.cases);
  const [dict, setDict] = useState<Dictionary | null>(null);
  const [draft, setDraft] = useState<Draft>(EMPTY);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [caseId, setCaseId] = useState('');
  const [codable, setCodable] = useState(true);
  const [counts, setCounts] = useState<DictCounts | null>(null);
  const [ranSet, setRanSet] = useState<WorkingSet | null>(null);
  const [perThousand, setPerThousand] = useState(false);
  const [variablesNote, setVariablesNote] = useState<string | null>(null);
  const [path, setPath] = useState('');
  const [format, setFormat] = useState<'csv' | 'skos'>('csv');
  const [language, setLanguage] = useState('en');
  const [byTop, setByTop] = useState(false);
  const [imported, setImported] = useState<DictImport | null>(null);
  const [fileNote, setFileNote] = useState<string | null>(null);

  const load = async () => {
    try {
      setDict(await call('dictionary.get', {}));
    } catch (e) {
      setError(toApiError(e).message);
    }
  };
  useEffect(() => {
    void load();
  }, []);

  const work = async (what: string, job: () => Promise<void>) => {
    setError(null);
    setBusy(what);
    try {
      await job();
    } catch (e) {
      setError(toApiError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const save = () =>
    work('save', async () => {
      const c = await call('dictionary.save', { id: draft.id, name: draft.name, description: draft.description, entries: entryList(draft.entries), rule_out: entryList(draft.ruleOut) });
      setDraft(EMPTY);
      setCounts(null);
      await load();
      announce(t('Kept the category {name}.', { name: c.name }));
    });

  const remove = (c: DictCategory) =>
    work('delete', async () => {
      setDict(await call('dictionary.delete', { id: c.id }));
      if (draft.id === c.id) setDraft(EMPTY);
      setCounts(null);
      announce(t('Removed the category {name}.', { name: c.name }));
    });

  const toAutoCode = (c: DictCategory) =>
    work('autocode', async () => {
      const r = await call('dictionary.search', { id: c.id });
      setAutoSetup({ method: 'words', query: r.query, scope: 'all', variable: null });
      goAutoCode('setup');
    });

  const scope = () => ({ ...(caseId ? { case_id: Number(caseId) } : {}), codable_only: codable });

  const count = () =>
    work('count', async () => {
      const setThen = appStore.get().workingSet;
      const r = await call('dictionary.counts', scope());
      setCounts(r);
      setRanSet(setThen);
      announce(dictionaryCountsSummary(r));
    });

  const keepVariables = () =>
    work('variables', async () => {
      const r = await call('dictionary.variables', { codable_only: codable, per_thousand: perThousand });
      const message = t('Kept {variables} for {cases}. They are in the Data editor and the case table.', {
        variables: tn(r.variables.length, { one: '{count} variable', other: '{count} variables' }),
        cases: tn(r.cases, { one: '{count} case', other: '{count} cases' }),
      });
      setVariablesNote(message);
      announce(message);
    });

  const where = async (purpose: 'export-file' | 'import-file', suggestion: string, ending: string): Promise<{ path: string; dialog: boolean } | null> => {
    const typed = cleanTypedPath(path);
    if (typed !== '') return { path: typed, dialog: false };
    const picked = await browsePath(purpose, suggestion, ending);
    if (!picked) {
      setError(t('Type the full path of the file, for example C:\\Research\\dictionary.csv'));
      return null;
    }
    setPath(picked);
    return { path: picked, dialog: true };
  };

  const exportCsv = () =>
    work('export', async () => {
      const w = await where('export-file', 'dictionary.csv', 'csv');
      if (!w) return;
      const r = await call('dictionary.export', { path: w.path, overwrite: w.dialog });
      setPath(r.path);
      const message = t('Saved the dictionary to {path}.', { path: r.path });
      setFileNote(message);
      announce(message);
    });

  const importFile = (apply: boolean) =>
    work('import', async () => {
      const w = await where('import-file', '', format === 'csv' ? 'csv' : 'ttl');
      if (!w) return;
      const r = await call('dictionary.import', { path: w.path, format, language, group_by_top: byTop, apply });
      setImported(r);
      setFileNote(null);
      if (apply) {
        setCounts(null);
        await load();
        announce(t('Added the file to the dictionary.'));
      }
    });

  const categories = dict?.categories ?? [];
  return (
    <section className="ac-card" aria-labelledby="h-text-dictionary" data-testid="text-dictionary">
      <h3 id="h-text-dictionary" className="bk-h3">{t('Dictionary')}</h3>
      <p className="help">{t('Categories of your own, such as Money, that gather words (fare), phrases (cost of living) and patterns (pric* finds price, prices and pricing). The project keeps them. A count of a category is a count of what a list of words matched, not of what a person coded, and it is kept apart from your codes. Nothing leaves this computer.')}</p>
      {error ? <Notice>{error}</Notice> : null}

      <h4 className="bk-h4">{t('Categories')}</h4>
      {categories.length === 0 ? (
        <p className="help" data-testid="dictionary-empty">{t('The dictionary has no category yet. Make one below, or add a file of categories.')}</p>
      ) : (
        <div className="table-scroll">
          <table className="data" data-testid="dictionary-table">
            <caption className="visually-hidden">{t('The categories of the dictionary')}</caption>
            <thead>
              <tr>
                <th scope="col">{t('Category')}</th>
                <th scope="col">{t('Words, phrases and patterns')}</th>
                <th scope="col">{t('Not counted inside')}</th>
                <th scope="col">{t('Actions')}</th>
              </tr>
            </thead>
            <tbody>
              {categories.map((c) => (
                <tr key={c.id} data-testid="dictionary-row">
                  <th scope="row">
                    {c.name}
                    {c.description ? <div className="muted">{c.description}</div> : null}
                  </th>
                  <td>{c.entries.map((e) => e.entry).join(', ')}</td>
                  <td>{c.rule_out.map((e) => e.entry).join(', ')}</td>
                  <td>
                    <div className="actions">
                      <Button onPress={() => setDraft(draftOf(c))} aria-label={t('Edit the category {name}', { name: c.name })} data-testid="dictionary-edit">{t('Edit')}</Button>
                      <Button onPress={() => void toAutoCode(c)} aria-label={t('Suggest codings for the words of {name} in Auto Code', { name: c.name })} data-testid="dictionary-autocode">{t('Suggest codings')}</Button>
                      <Button onPress={() => void remove(c)} aria-label={t('Remove the category {name}', { name: c.name })} data-testid="dictionary-delete">{t('Remove')}</Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <p className="help">{t('Suggest codings opens Auto Code with the category’s words as the search. You choose the code there and accept or reject each passage. A word the category does not count inside leaves out the whole passage there.')}</p>

      <fieldset className="field" data-testid="dictionary-form">
        <legend>{draft.id === null ? t('A new category') : t('Change the category {name}', { name: categories.find((c) => c.id === draft.id)?.name ?? '' })}</legend>
        <div className="field">
          <label htmlFor="dict-name">{t('Name')}</label>
          <input id="dict-name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} data-testid="dictionary-name" />
        </div>
        <div className="field">
          <label htmlFor="dict-description">{t('What it is for (optional)')}</label>
          <input id="dict-description" value={draft.description} onChange={(e) => setDraft({ ...draft, description: e.target.value })} data-testid="dictionary-description" />
        </div>
        <div className="field">
          <label htmlFor="dict-entries">{t('Words, phrases and patterns, one on each line')}</label>
          <textarea id="dict-entries" rows={5} value={draft.entries} onChange={(e) => setDraft({ ...draft, entries: e.target.value })} aria-describedby="dict-entries-help" data-testid="dictionary-entries" />
          <p id="dict-entries-help" className="help">{t('Capitals do not matter. A * stands for any letters and a ? for one. A match inside a longer match of the same category counts once.')}</p>
        </div>
        <div className="field">
          <label htmlFor="dict-rule-out">{t('Words and phrases a match is not counted inside (optional), one on each line')}</label>
          <textarea id="dict-rule-out" rows={2} value={draft.ruleOut} onChange={(e) => setDraft({ ...draft, ruleOut: e.target.value })} aria-describedby="dict-rule-out-help" data-testid="dictionary-rule-out" />
          <p id="dict-rule-out-help" className="help">{t('For example, free time in a category that counts free.')}</p>
        </div>
        <div className="actions">
          <Button className="primary" onPress={() => void save()} isDisabled={busy !== null} data-testid="dictionary-save">{draft.id === null ? t('Add the category') : t('Keep the changes')}</Button>
          {draft.id !== null || draft.name !== '' || draft.entries !== '' ? <Button onPress={() => setDraft(EMPTY)}>{t('Clear the form')}</Button> : null}
        </div>
      </fieldset>

      <h4 className="bk-h4">{t('Count the categories')}</h4>
      <div className="field">
        <label htmlFor="dict-case">{t('Documents')}</label>
        <select id="dict-case" value={caseId} onChange={(e) => setCaseId(e.target.value)}>
          <option value="">{t('Every document')}</option>
          {cases.map((c) => (
            <option key={c.id} value={c.id}>{t('The documents of the case {name}', { name: c.name })}</option>
          ))}
        </select>
      </div>
      <Tick isSelected={codable} onChange={setCodable} testId="dictionary-codable">{t('Read only the passages that can be coded (leave out an interviewer’s turns)')}</Tick>
      <div className="actions">
        <Button className="primary" onPress={() => void count()} isDisabled={busy !== null || categories.length === 0} data-testid="dictionary-count">{busy === 'count' ? t('Counting…') : t('Count')}</Button>
      </div>
      {counts ? (
        <div data-testid="dictionary-counts">
          <StaleSet since={ranSet} what="results" />
          <p role="status" data-testid="dictionary-counts-summary">{dictionaryCountsSummary(counts)}</p>
          <div className="table-scroll">
            <table className="data" data-testid="dictionary-count-table">
              <caption className="visually-hidden">{t('How often each category matched')}</caption>
              <thead>
                <tr>
                  <th scope="col">{t('Category')}</th>
                  <th scope="col" className="num">{t('Matches')}</th>
                  <th scope="col" className="num">{t('Passages')}</th>
                  <th scope="col" className="num">{t('Documents')}</th>
                  <th scope="col" className="num">{t('Cases')}</th>
                  <th scope="col" className="num">{t('Not counted')}</th>
                  <th scope="col">{t('Most matched')}</th>
                </tr>
              </thead>
              <tbody>
                {counts.categories.map((c) => (
                  <tr key={c.id} data-testid="dictionary-count-row">
                    <th scope="row">{c.name}</th>
                    <td className="num">{num(c.matches)}</td>
                    <td className="num">{num(c.passages)}</td>
                    <td className="num">{num(c.documents)}</td>
                    <td className="num">{num(c.cases)}</td>
                    <td className="num">{num(c.ruled_out)}</td>
                    <td>{c.by_entry.slice(0, 5).map(([e, n]) => `${e} (${num(n)})`).join(', ')}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {[
            { rows: counts.documents, label: t('Document'), caption: t('Matches of each category in each document'), id: 'dictionary-by-document' },
            { rows: counts.cases, label: t('Case'), caption: t('Matches of each category in each case'), id: 'dictionary-by-case' },
          ]
            .filter((g) => g.rows.length > 0)
            .map((g) => (
              <div className="table-scroll" key={g.id}>
                <table className="data" data-testid={g.id}>
                  <caption>{g.caption}</caption>
                  <thead>
                    <tr>
                      <th scope="col">{g.label}</th>
                      <th scope="col" className="num">{t('Words')}</th>
                      {counts.categories.map((c) => <th scope="col" className="num" key={c.id}>{c.name}</th>)}
                    </tr>
                  </thead>
                  <tbody>
                    {g.rows.map((r) => (
                      <tr key={r.id}>
                        <th scope="row">{r.name}</th>
                        <td className="num">{num(r.words)}</td>
                        {r.matches.map((m, i) => <td className="num" key={counts.categories[i].id}>{num(m)}</td>)}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
        </div>
      ) : null}
      {cases.length > 0 && categories.length > 0 ? (
        <>
          <Tick isSelected={perThousand} onChange={setPerThousand} testId="dictionary-per-thousand">{t('Keep matches for every 1,000 words, so long and short interviews compare')}</Tick>
          <div className="actions">
            <Button onPress={() => void keepVariables()} isDisabled={busy !== null} data-testid="dictionary-variables">{t('Keep the counts as variables of cases')}</Button>
          </div>
          <p className="help">{t('Each category becomes a variable named “Dictionary: ” and its name, counted over every document of each case. Made again, the variables are brought up to date. Undo takes them back one at a time.')}</p>
          {variablesNote ? <p className="help" role="status" data-testid="dictionary-variables-note">{variablesNote}</p> : null}
        </>
      ) : null}

      <h4 className="bk-h4">{t('Files')}</h4>
      <p className="help">{t('Share a dictionary between projects as a CSV file: one line for each word, with its category. A file from elsewhere with the columns category and entry is read too, and so is a SKOS vocabulary written in Turtle (a .ttl file), where each concept becomes a category of its labels.')}</p>
      <div className="field">
        <label htmlFor="dict-path">{t('File')}</label>
        <input id="dict-path" value={path} onChange={(e) => setPath(e.target.value)} placeholder={nativeDialogsAvailable ? t('Leave empty to choose with a dialog') : t('The full path of the file')} data-testid="dictionary-path" />
      </div>
      <div className="team-sample">
        <div className="field">
          <label htmlFor="dict-format">{t('Kind of file to read')}</label>
          <select id="dict-format" value={format} onChange={(e) => setFormat(e.target.value as 'csv' | 'skos')} data-testid="dictionary-format">
            <option value="csv">{t('CSV (category, entry)')}</option>
            <option value="skos">{t('SKOS vocabulary in Turtle')}</option>
          </select>
        </div>
        {format === 'skos' ? (
          <div className="field">
            <label htmlFor="dict-language">{t('Language of the labels (en, de, fr…)')}</label>
            <input id="dict-language" value={language} onChange={(e) => setLanguage(e.target.value)} size={6} />
          </div>
        ) : null}
      </div>
      {format === 'skos' ? <Tick isSelected={byTop} onChange={setByTop} testId="dictionary-by-top">{t('Make a category of each top concept only, holding the labels of every concept below it')}</Tick> : null}
      <div className="actions">
        <Button onPress={() => void importFile(false)} isDisabled={busy !== null} data-testid="dictionary-look">{t('Look at the file')}</Button>
        <Button onPress={() => void importFile(true)} isDisabled={busy !== null} data-testid="dictionary-import">{t('Add it to the dictionary')}</Button>
        <Button onPress={() => void exportCsv()} isDisabled={busy !== null || categories.length === 0} data-testid="dictionary-export">{t('Save the dictionary as CSV')}</Button>
      </div>
      {fileNote ? <p className="help" role="status">{fileNote}</p> : null}
      {imported ? (
        <div data-testid="dictionary-import-result">
          <p role="status">
            {imported.applied ? t('Added from the file:') : t('The file would add:')}{' '}
            {imported.categories.length === 0
              ? t('nothing.')
              : imported.categories
                  .map((c) =>
                    t('{name} ({state}, {entries})', {
                      name: c.name,
                      state: c.new ? t('new') : t('already there'),
                      entries: tn(c.entries + c.rule_out, { one: '{count} new entry', other: '{count} new entries' }),
                    }),
                  )
                  .join('; ')}
          </p>
          {imported.problems.length > 0 ? (
            <details>
              <summary>{tn(imported.problems.length, { one: '{count} line could not be read', other: '{count} lines could not be read' })}</summary>
              <ul>
                {imported.problems.slice(0, 50).map((p, i) => <li key={i}>{p}</li>)}
              </ul>
            </details>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
