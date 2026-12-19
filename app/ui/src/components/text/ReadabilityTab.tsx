import { useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { easeLabel, readabilitySummary } from '../../lib/textAnalytics';
import { announce } from '../../state/announce';
import { appStore, useApp } from '../../state/app';
import type { WorkingSet } from '../../lib/workingSet';
import type { ReadabilityFigures, ReadabilityReport } from '../../types';
import { Notice } from '../common';
import { StaleSet } from '../WorkingSet';
import { Tick } from '../Tick';
import { num, t } from '../../i18n';

/**
 * Readability (decision 221): for each document, how long its sentences and words are, and the two Flesch figures drawn from them. The page
 * says what they are: counts and two formulas made for English prose, with sentences and syllables estimated, not a judgment of the text.
 */
export function ReadabilityTab() {
  const cases = useApp((s) => s.cases);
  const [caseId, setCaseId] = useState('');
  const [codable, setCodable] = useState(true);
  const [result, setResult] = useState<ReadabilityReport | null>(null);
  const [ranSet, setRanSet] = useState<WorkingSet | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async () => {
    setError(null);
    setBusy(true);
    const setThen = appStore.get().workingSet;
    try {
      const r = await call('analytics.readability', { ...(caseId ? { case_id: Number(caseId) } : {}), codable_only: codable });
      setResult(r);
      setRanSet(setThen);
      announce(readabilitySummary(r));
    } catch (e) {
      setResult(null);
      setError(toApiError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const one = (n: number) => num(n, { maximumFractionDigits: 1 });
  const cells = (f: ReadabilityFigures) => (
    <>
      <td className="num">{num(f.words)}</td>
      <td className="num">{num(f.sentences)}</td>
      <td className="num">{one(f.words_per_sentence)}</td>
      <td className="num">{num(f.syllables_per_word, { maximumFractionDigits: 2 })}</td>
      <td className="num">{one(f.long_word_share)}</td>
      <td className="num">{one(f.reading_ease)} <span className="muted">({easeLabel(f.reading_ease)})</span></td>
      <td className="num">{one(f.grade_level)}</td>
    </>
  );

  return (
    <section className="ac-card" aria-labelledby="h-text-readability" data-testid="text-readability">
      <h3 id="h-text-readability" className="bk-h3">{t('Readability')}</h3>
      <p className="help">{t('How long the sentences and words of each document are, and two figures drawn from them: Flesch reading ease (higher is easier; most plain writing is 60 to 70) and the Flesch–Kincaid grade level (a school grade in the United States). They were made for written English. Sentences are found from their end marks and the ends of lines, and syllables from the vowels in a word, so both are estimates. Speech written down reads as easier than it sounds. A figure describes the words; it does not judge the speaker. Nothing leaves this computer.')}</p>
      {error ? <Notice>{error}</Notice> : null}
      <div className="field">
        <label htmlFor="readability-case">{t('Documents')}</label>
        <select id="readability-case" value={caseId} onChange={(e) => setCaseId(e.target.value)}>
          <option value="">{t('Every document')}</option>
          {cases.map((c) => (
            <option key={c.id} value={c.id}>{t('The documents of the case {name}', { name: c.name })}</option>
          ))}
        </select>
      </div>
      <Tick isSelected={codable} onChange={setCodable} testId="readability-codable">{t('Read only the passages that can be coded (leave out an interviewer’s turns)')}</Tick>
      <div className="actions">
        <Button className="primary" onPress={() => void run()} isDisabled={busy} data-testid="readability-run">{busy ? t('Reading…') : t('Work out the figures')}</Button>
      </div>

      {result ? (
        <div data-testid="readability-result">
          <StaleSet since={ranSet} what="results" />
          <p role="status" data-testid="readability-summary">{readabilitySummary(result)}</p>
          {result.documents.length > 0 ? (
            <div className="table-scroll">
              <table className="data" data-testid="readability-table">
                <caption className="visually-hidden">{t('Readability of each document')}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t('Document')}</th>
                    <th scope="col" className="num">{t('Words')}</th>
                    <th scope="col" className="num">{t('Sentences')}</th>
                    <th scope="col" className="num">{t('Words per sentence')}</th>
                    <th scope="col" className="num">{t('Syllables per word')}</th>
                    <th scope="col" className="num">{t('Long words (%)')}</th>
                    <th scope="col" className="num">{t('Reading ease')}</th>
                    <th scope="col" className="num">{t('Grade level')}</th>
                  </tr>
                </thead>
                <tbody>
                  {result.documents.map((d) => (
                    <tr key={d.source_id} data-testid="readability-row">
                      <th scope="row">{d.name}{d.few_words ? <span className="muted"> {t('(fewer than 100 words)')}</span> : null}</th>
                      {cells(d)}
                    </tr>
                  ))}
                </tbody>
                {result.documents.length > 1 ? (
                  <tfoot>
                    <tr data-testid="readability-all">
                      <th scope="row">{t('All of them together')}</th>
                      {cells(result.all)}
                    </tr>
                  </tfoot>
                ) : null}
              </table>
            </div>
          ) : null}
          <p className="help">{t('Long words have three syllables or more. The row for all of them together counts every word and sentence as one text; it is not an average of the documents.')}</p>
        </div>
      ) : null}
    </section>
  );
}
