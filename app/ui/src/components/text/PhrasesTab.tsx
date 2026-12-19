import { useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { phraseList } from '../../lib/textAnalytics';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { WorkingSet } from '../../lib/workingSet';
import type { PhraseReport } from '../../types';
import { Notice } from '../common';
import { StaleSet } from '../WorkingSet';
import { Tick } from '../Tick';
import { LeaveOutWords } from './LeaveOutWords';
import { num, t, tn } from '../../i18n';

/** What was found, in one sentence. */
export function phrasesSummary(r: PhraseReport): string {
  if (r.phrases.length === 0) return t('No phrase came up often enough in the {passages} passages read.', { passages: num(r.passages) });
  const shown = r.found > r.phrases.length ? t('{shown} of {found} phrases shown', { shown: num(r.phrases.length), found: num(r.found) }) : tn(r.found, { one: '{count} phrase found', other: '{count} phrases found' });
  return t('{shown} in {passages} passages of {documents}.', { shown, passages: num(r.passages), documents: tn(r.documents, { one: '{count} document', other: '{count} documents' }) });
}

/**
 * Phrases (decision 222): runs of two to five words that come up in several passages, so that "cost of living" is counted as one thing. A
 * phrase that only ever appears inside a longer one is left out, and so is one that starts or ends with a common English word, unless asked.
 */
export function PhrasesTab({ onSee }: { onSee: (phrase: string) => void }) {
  const cases = useApp((s) => s.cases);
  const [caseId, setCaseId] = useState('');
  const [minWords, setMinWords] = useState('2');
  const [maxWords, setMaxWords] = useState('5');
  const [minPassages, setMinPassages] = useState('3');
  const [trim, setTrim] = useState(true);
  const [codable, setCodable] = useState(true);
  const [own, setOwn] = useState('');
  const [result, setResult] = useState<PhraseReport | null>(null);
  const [ranSet, setRanSet] = useState<WorkingSet | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async () => {
    setError(null);
    setBusy(true);
    const setThen = appStore.get().workingSet;
    try {
      const r = await call('analytics.phrases', {
        ...(caseId ? { case_id: Number(caseId) } : {}),
        min_words: Number(minWords),
        max_words: Number(maxWords),
        min_passages: Number(minPassages),
        trim_common: trim,
        codable_only: codable,
        leave_out: phraseList(own),
        limit: 200,
      });
      setResult(r);
      setRanSet(setThen);
      announce(phrasesSummary(r));
    } catch (e) {
      setResult(null);
      setError(toApiError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const sizes = [2, 3, 4, 5];
  return (
    <section className="ac-card" aria-labelledby="h-text-phrases" data-testid="text-phrases">
      <h3 id="h-text-phrases" className="bk-h3">{t('Phrases')}</h3>
      <p className="help">{t('Runs of words that come up in several passages, such as “cost of living”, counted as one thing. A phrase never runs past the end of a passage. A shorter phrase that only ever appears inside a longer one is not listed again. Nothing leaves this computer.')}</p>
      {error ? <Notice>{error}</Notice> : null}
      <div className="field">
        <label htmlFor="phrases-case">{t('Documents')}</label>
        <select id="phrases-case" value={caseId} onChange={(e) => setCaseId(e.target.value)}>
          <option value="">{t('Every document')}</option>
          {cases.map((c) => (
            <option key={c.id} value={c.id}>{t('The documents of the case {name}', { name: c.name })}</option>
          ))}
        </select>
      </div>
      <div className="team-sample">
        <div className="field">
          <label htmlFor="phrases-min">{t('Fewest words in a phrase')}</label>
          <select id="phrases-min" value={minWords} onChange={(e) => setMinWords(e.target.value)} data-testid="phrases-min">
            {sizes.map((n) => <option key={n} value={n}>{num(n)}</option>)}
          </select>
        </div>
        <div className="field">
          <label htmlFor="phrases-max">{t('Most words in a phrase')}</label>
          <select id="phrases-max" value={maxWords} onChange={(e) => setMaxWords(e.target.value)} data-testid="phrases-max">
            {sizes.map((n) => <option key={n} value={n}>{num(n)}</option>)}
          </select>
        </div>
        <div className="field">
          <label htmlFor="phrases-passages">{t('Found in at least this many passages')}</label>
          <input id="phrases-passages" type="number" min={1} max={1000} value={minPassages} onChange={(e) => setMinPassages(e.target.value)} data-testid="phrases-passages" />
        </div>
      </div>
      <Tick isSelected={trim} onChange={setTrim} testId="phrases-trim">{t('Leave out a phrase that starts or ends with a common English word (of the, and I)')}</Tick>
      <Tick isSelected={codable} onChange={setCodable} testId="phrases-codable">{t('Read only the passages that can be coded (leave out an interviewer’s turns)')}</Tick>
      <LeaveOutWords id="phrases" own={own} onOwn={setOwn} />
      <div className="actions">
        <Button className="primary" onPress={() => void run()} isDisabled={busy || Number(minWords) > Number(maxWords)} data-testid="phrases-run">{busy ? t('Reading…') : t('Find phrases')}</Button>
      </div>
      {Number(minWords) > Number(maxWords) ? <p className="help">{t('The fewest words cannot be more than the most.')}</p> : null}

      {result ? (
        <div data-testid="phrases-result">
          <StaleSet since={ranSet} what="results" />
          <p role="status" data-testid="phrases-summary">{phrasesSummary(result)}</p>
          {result.phrases.length > 0 ? (
            <div className="table-scroll">
              <table className="data" data-testid="phrases-table">
                <caption className="visually-hidden">{t('Phrases found')}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t('Phrase')}</th>
                    <th scope="col" className="num">{t('Words')}</th>
                    <th scope="col" className="num">{t('Passages')}</th>
                    <th scope="col" className="num">{t('Times')}</th>
                    <th scope="col" className="num">{t('Documents')}</th>
                    <th scope="col" className="num">{t('Cases')}</th>
                    <th scope="col">{t('In context')}</th>
                  </tr>
                </thead>
                <tbody>
                  {result.phrases.map((p) => (
                    <tr key={p.phrase} data-testid="phrases-row">
                      <th scope="row">{p.phrase}</th>
                      <td className="num">{num(p.words)}</td>
                      <td className="num">{num(p.passages)}</td>
                      <td className="num">{num(p.count)}</td>
                      <td className="num">{num(p.documents)}</td>
                      <td className="num">{num(p.cases)}</td>
                      <td>
                        <Button className="link" onPress={() => onSee(p.phrase)} aria-label={t('See “{phrase}” in context', { phrase: p.phrase })}>{t('See')}</Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
