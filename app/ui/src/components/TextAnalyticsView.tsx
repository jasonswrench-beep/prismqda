import { useEffect, useMemo, useState } from 'react';
import { Button, Input, Label, Tab, TabList, TabPanel, Tabs, Text, TextField } from 'react-aria-components';
import { call, toApiError } from '../bridge';
import { barWidth, contextSummary, frequencySummary, phraseList, shareOf } from '../lib/textAnalytics';
import { pathLabel } from '../lib/tree';
import { openAt } from '../state/actions';
import { announce } from '../state/announce';
import { appStore, useApp } from '../state/app';
import type { WorkingSet } from '../lib/workingSet';
import type { WordContexts, WordFrequencies } from '../types';
import { Notice } from './common';
import { RelatedWords } from './RelatedWords';
import { StaleSet } from './WorkingSet';
import { Tick } from './Tick';
import { LeaveOutWords } from './text/LeaveOutWords';
import { DictionaryTab } from './text/DictionaryTab';
import { PhrasesTab } from './text/PhrasesTab';
import { ReadabilityTab } from './text/ReadabilityTab';
import { SentimentTab } from './text/SentimentTab';
import { TopicsTab } from './text/TopicsTab';
import { compareText, num, t } from '../i18n';

/**
 * Text Analytics, the first part: which words the documents use, and where a word is used. A word is a run of letters or digits, written
 * in lower case; nothing is guessed and no dictionary is used, so the common words that can be left out are English only. A picture's
 * description is not counted.
 */
type TextTab = 'words' | 'context' | 'phrases' | 'dictionary' | 'topics' | 'sentiment' | 'readability';

export function TextAnalyticsView() {
  const [tab, setTab] = useState<TextTab>('words');
  const [lookup, setLookup] = useState<{ word: string; n: number } | null>(null);

  return (
    <main id="main-content" tabIndex={-1} className="view-page text-page" aria-labelledby="h-text">
      <h2 id="h-text">{t('Text Analytics')}</h2>
      <p className="help">{t('Which words your documents use, and where a word is used. A word is a run of letters or digits, written in lower case. Nothing is guessed, and the words that can be left out as common are English ones; turn that off for another language. A picture\'s description is not counted.')}</p>
      <Tabs selectedKey={tab} onSelectionChange={(k) => setTab(k as TextTab)} className="bk-editor-tabs">
        <TabList aria-label={t('Text Analytics')} className="bk-editor-tablist">
          <Tab id="words" className="bk-tab" data-testid="text-tab-words">{t('Word frequencies')}</Tab>
          <Tab id="context" className="bk-tab" data-testid="text-tab-context">{t('Keywords in context')}</Tab>
          <Tab id="phrases" className="bk-tab" data-testid="text-tab-phrases">{t('Phrases')}</Tab>
          <Tab id="dictionary" className="bk-tab" data-testid="text-tab-dictionary">{t('Dictionary')}</Tab>
          <Tab id="topics" className="bk-tab" data-testid="text-tab-topics">{t('Topics')}</Tab>
          <Tab id="sentiment" className="bk-tab" data-testid="text-tab-sentiment">{t('Sentiment')}</Tab>
          <Tab id="readability" className="bk-tab" data-testid="text-tab-readability">{t('Readability')}</Tab>
        </TabList>
        <TabPanel id="words" className="bk-editor-panel">
          <WordsTab
            onSee={(word) => {
              setLookup({ word, n: (lookup?.n ?? 0) + 1 });
              setTab('context');
            }}
          />
        </TabPanel>
        <TabPanel id="context" className="bk-editor-panel">
          <ContextTab lookup={lookup} />
        </TabPanel>
        <TabPanel id="phrases" className="bk-editor-panel">
          <PhrasesTab
            onSee={(phrase) => {
              setLookup({ word: phrase, n: (lookup?.n ?? 0) + 1 });
              setTab('context');
            }}
          />
        </TabPanel>
        <TabPanel id="dictionary" className="bk-editor-panel">
          <DictionaryTab />
        </TabPanel>
        <TabPanel id="topics" className="bk-editor-panel">
          <TopicsTab />
        </TabPanel>
        <TabPanel id="sentiment" className="bk-editor-panel">
          <SentimentTab />
        </TabPanel>
        <TabPanel id="readability" className="bk-editor-panel">
          <ReadabilityTab />
        </TabPanel>
      </Tabs>
    </main>
  );
}

function WordsTab({ onSee }: { onSee: (word: string) => void }) {
  const cases = useApp((s) => s.cases);
  const codes = useApp((s) => s.codes);
  const [caseId, setCaseId] = useState('');
  const [codeId, setCodeId] = useState('');
  const [common, setCommon] = useState(true);
  const [stem, setStem] = useState(false);
  const [general, setGeneral] = useState(false);
  const [own, setOwn] = useState('');
  const [apart, setApart] = useState('');
  const [codable, setCodable] = useState(true);
  const [ofCode, setOfCode] = useState(false);
  const [minLength, setMinLength] = useState('3');
  const [limit, setLimit] = useState('100');
  const [result, setResult] = useState<WordFrequencies | null>(null);
  const [ranSet, setRanSet] = useState<WorkingSet | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const activeCodes = useMemo(() => codes.filter((c) => c.status === 'active').sort((a, b) => compareText(pathLabel(codes, a.id), pathLabel(codes, b.id))), [codes]);

  const count = async (keepApart = apart) => {
    setError(null);
    setBusy(true);
    const setThen = appStore.get().workingSet;
    try {
      const r = await call('analytics.words', {
        ...(caseId ? { case_id: Number(caseId) } : {}),
        ...(codeId ? { code_ids: [Number(codeId)] } : {}),
        leave_out_common: common,
        stem,
        leave_out_general: general,
        leave_out: phraseList(own),
        ...(stem ? { keep_apart: phraseList(keepApart) } : {}),
        codable_only: codable,
        min_length: Math.max(1, Math.floor(Number(minLength)) || 1),
        limit: Math.max(1, Math.floor(Number(limit)) || 100),
      });
      setResult(r);
      setRanSet(setThen);
      setOfCode(codeId !== '');
      announce(frequencySummary(r, codeId !== ''));
    } catch (e) {
      setError(toApiError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const max = result?.words[0]?.count ?? 0;
  return (
    <section className="ac-card" aria-labelledby="h-text-words" data-testid="text-words">
      <h3 id="h-text-words" className="bk-h3">{t('Word frequencies')}</h3>
      {error ? <Notice>{error}</Notice> : null}
      <div className="field">
        <label htmlFor="text-case">{t('Documents')}</label>
        <select id="text-case" value={caseId} onChange={(e) => setCaseId(e.target.value)}>
          <option value="">{t('Every document')}</option>
          {cases.map((c) => (
            <option key={c.id} value={c.id}>{t('The documents of the case {name}', { name: c.name })}</option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor="text-code">{t('Words')}</label>
        <select id="text-code" value={codeId} onChange={(e) => setCodeId(e.target.value)}>
          <option value="">{t('Every word')}</option>
          {activeCodes.map((c) => (
            <option key={c.id} value={c.id}>{t('Only the words inside passages coded {name}', { name: pathLabel(codes, c.id) })}</option>
          ))}
        </select>
      </div>
      <Tick isSelected={common} onChange={setCommon} testId="text-common">{t('Leave out common English words (the, and, of, and so on)')}</Tick>
      <LeaveOutWords id="text" general={general} onGeneral={setGeneral} own={own} onOwn={setOwn} />
      <Tick isSelected={stem} onChange={setStem} testId="text-stem">{t('Count the forms of an English word together (connect, connected, connecting)')}</Tick>
      {stem ? (
        <TextField value={apart} onChange={setApart} className="field">
          <Label>{t('Words to count on their own (separate them with commas)')}</Label>
          <Input data-testid="text-apart" />
        </TextField>
      ) : null}
      <Tick isSelected={codable} onChange={setCodable} testId="text-codable">{t('Count only the passages that can be coded: not the turns left out of coding (an interviewer, for example), speaker names, or the heading of a transcript')}</Tick>
      <div className="team-sample">
        <TextField value={minLength} onChange={setMinLength} className="field" type="number">
          <Label>{t('Shortest word, in letters')}</Label>
          <Input min={1} />
        </TextField>
        <TextField value={limit} onChange={setLimit} className="field" type="number">
          <Label>{t('How many words to list')}</Label>
          <Input min={1} />
        </TextField>
      </div>
      <div className="actions">
        <Button className="primary" onPress={() => void count()} isDisabled={busy} data-testid="text-count">{busy ? t('Counting…') : t('Count the words')}</Button>
      </div>

      {result ? (
        <div data-testid="text-result">
          <StaleSet since={ranSet} what="results" />
          <p role="status" data-testid="text-summary">{frequencySummary(result, ofCode)}</p>
          {result.words.length > 0 ? (
            <div className="table-wrap" tabIndex={-1}>
              <table className="data" data-testid="text-table">
                <caption>{t('The commonest words')}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t('Word')}</th>
                    <th scope="col">{t('Times used')}</th>
                    <th scope="col">{t('Share')}</th>
                    <th scope="col">{t('In documents')}</th>
                    <th scope="col">{t('In passages')}</th>
                    {cases.length > 0 ? <th scope="col">{t('In cases')}</th> : null}
                    {result.words.some((w) => w.forms.length > 0) ? <th scope="col">{t('Forms counted together')}</th> : null}
                    <th scope="col"><span className="visually-hidden">{t('Bar')}</span></th>
                    <th scope="col"><span className="visually-hidden">{t('Where it is used')}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {result.words.map((w) => (
                    <tr key={w.word}>
                      <th scope="row">{w.word}</th>
                      <td>{num(w.count)}</td>
                      <td>{shareOf(w.count, result.counted_words)}</td>
                      <td>{num(w.documents)}</td>
                      <td>{num(w.passages)}</td>
                      {cases.length > 0 ? <td>{num(w.cases)}</td> : null}
                      {result.words.some((x) => x.forms.length > 0) ? <td data-testid="text-forms">{w.forms.map((f) => t('{word} ({count})', { word: f.word, count: num(f.count) })).join(', ')}
                        {w.forms.length > 1 ? (
                          <>
                            {' '}
                            <Button
                              className="bk-link"
                              aria-label={t('Count the forms of {word} one by one', { word: w.word })}
                              onPress={() => {
                                const next = [...new Set([...phraseList(apart), ...w.forms.map((f) => f.word)])].join(', ');
                                setApart(next);
                                void count(next);
                              }}
                              data-testid="text-split"
                            >{t('Count one by one')}</Button>
                          </>
                        ) : null}
                      </td> : null}
                      <td aria-hidden="true">
                        <span className="text-bar" style={{ width: `${barWidth(w.count, max)}%` }} />
                      </td>
                      <td>
                        <Button onPress={() => onSee(w.word)} aria-label={t('See where {word} is used', { word: w.word })}>{t('See where')}</Button>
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

/** How many uses are listed at first, and how many more each time. */
const CONTEXTS = 200;

function ContextTab({ lookup }: { lookup: { word: string; n: number } | null }) {
  const cases = useApp((s) => s.cases);
  const [query, setQuery] = useState('');
  // While a related word is looked up, the word the person searched for, so the related words stay offered and the search can go back.
  const [from, setFrom] = useState<string | null>(null);
  const [caseId, setCaseId] = useState('');
  const [around, setAround] = useState('6');
  const [codable, setCodable] = useState(false);
  const [result, setResult] = useState<WordContexts | null>(null);
  const [ranSet, setRanSet] = useState<WorkingSet | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const search = async (wanted?: string, limit = CONTEXTS) => {
    const q = (wanted ?? query).trim();
    setError(null);
    if (q === '') return setError(t('Type a word, or the words of a phrase, to look for.'));
    setBusy(true);
    const setThen = appStore.get().workingSet;
    try {
      const r = await call('analytics.kwic', { query: q, ...(caseId ? { case_id: Number(caseId) } : {}), words_around: Math.max(0, Math.floor(Number(around)) || 0), limit, codable_only: codable });
      setResult(r);
      setRanSet(setThen);
      announce(contextSummary(r));
    } catch (e) {
      setError(toApiError(e).message);
    } finally {
      setBusy(false);
    }
  };

  // A word chosen on the frequencies is looked up here as soon as this tab is shown.
  useEffect(() => {
    if (lookup) {
      setQuery(lookup.word);
      setFrom(null);
      void search(lookup.word);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lookup?.n]);

  return (
    <section className="ac-card" aria-labelledby="h-text-context" data-testid="text-context">
      <h3 id="h-text-context" className="bk-h3">{t('Keywords in context')}</h3>
      {error ? <Notice>{error}</Notice> : null}
      <TextField
        value={query}
        onChange={(v) => {
          setQuery(v);
          setFrom(null);
        }}
        className="field"
      >
        <Label>{t('A word, or the words of a phrase')}</Label>
        <Input data-testid="text-query" />
        <Text slot="description">{t('A * stands for any letters and a ? for one: meeting* also finds meetings.')}</Text>
      </TextField>
      <div className="team-sample">
        <div className="field">
          <label htmlFor="kwic-case">{t('Documents')}</label>
          <select id="kwic-case" value={caseId} onChange={(e) => setCaseId(e.target.value)}>
            <option value="">{t('Every document')}</option>
            {cases.map((c) => (
              <option key={c.id} value={c.id}>{t('The documents of the case {name}', { name: c.name })}</option>
            ))}
          </select>
        </div>
        <TextField value={around} onChange={setAround} className="field" type="number">
          <Label>{t('Words to show on each side')}</Label>
          <Input min={0} />
        </TextField>
      </div>
      <Tick isSelected={codable} onChange={setCodable} testId="kwic-codable">{t('Look only in the passages that can be coded')}</Tick>
      <div className="actions">
        <Button className="primary" onPress={() => void search()} isDisabled={busy} data-testid="text-search">{busy ? t('Looking…') : t('Find it')}</Button>
        {from !== null ? (
          <Button
            onPress={() => {
              setQuery(from);
              setFrom(null);
              void search(from);
            }}
            isDisabled={busy}
            data-testid="kwic-back"
          >
            {t('Back to {word}', { word: from })}
          </Button>
        ) : null}
      </div>
      <RelatedWords
        query={from ?? query}
        place={caseId ? { case_id: Number(caseId) } : {}}
        followSet
        onLook={(word) => {
          setFrom((f) => f ?? query.trim());
          setQuery(word);
          void search(word);
        }}
      />
      {result ? (
        <div data-testid="kwic-result">
          <StaleSet since={ranSet} what="results" />
          <p role="status" data-testid="kwic-summary">{contextSummary(result)}</p>
          {result.items.length > 0 ? (
            <div className="table-wrap" tabIndex={-1}>
              <table className="data text-kwic" data-testid="kwic-table">
                <caption>{t('Where the word is used')}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t('Document')}</th>
                    <th scope="col">{t('Before')}</th>
                    <th scope="col">{t('The word')}</th>
                    <th scope="col">{t('After')}</th>
                    <th scope="col"><span className="visually-hidden">{t('Open')}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {result.items.map((c) => (
                    <tr key={`${c.source_id}-${c.start}`}>
                      <th scope="row">{c.source_name}</th>
                      <td className="text-before">{c.left}</td>
                      <td><strong>{c.hit}</strong></td>
                      <td>{c.right}</td>
                      <td>
                        <Button onPress={() => void openAt(c.source_id, c.start, c.end)} aria-label={t('Open {source_name} at this word', { source_name: c.source_name })}>{t('Open')}</Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
          {result.items.length < result.total ? (
            <div className="actions">
              <Button onPress={() => void search(undefined, result.items.length + CONTEXTS)} isDisabled={busy} data-testid="kwic-more">{t('List {count} more', { count: num(Math.min(CONTEXTS, result.total - result.items.length)) })}</Button>
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
