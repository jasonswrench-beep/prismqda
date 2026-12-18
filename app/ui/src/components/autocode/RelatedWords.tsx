// Related words in search (decision 215): beside the words of an Auto Code run, the other forms of each word and the words the documents
// use in the same places, for the person to tick. Nothing is added to the search until a word is ticked and added, and no model is used.

import { useState } from 'react';
import { Button, Checkbox } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { engineText } from '../../i18n/engine';
import { relatedCounts, widenQuery } from '../../lib/autocode';
import { announce } from '../../state/announce';
import type { RelatedTerm, RelatedWord, RelatedWords as Related } from '../../types';
import { Box } from '../ai/shared';
import { Notice } from '../common';
import { t, tn } from '../../i18n';

/** Where the run looks, as the engine takes it for related words. */
export interface RelatedPlace {
  source_ids?: number[];
  case_id?: number;
}

export function RelatedWords(props: { query: string; place: RelatedPlace | null; onAdd: (query: string) => void; readOnly?: boolean }) {
  const [found, setFound] = useState<{ key: string; list: Related } | null>(null);
  const [ticked, setTicked] = useState<Record<number, string[]>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const key = JSON.stringify([props.query, props.place]);
  const stale = found !== null && found.key !== key;
  const count = Object.values(ticked).reduce((n, w) => n + w.length, 0);

  const look = async () => {
    setError(null);
    if (props.query.trim() === '') {
      const m = t('Type a word to find first, then look for related words.');
      setError(m);
      announce(m, 'assertive');
      return;
    }
    if (props.place === null) {
      const m = t('Choose where to look first.');
      setError(m);
      announce(m, 'assertive');
      return;
    }
    setBusy(true);
    try {
      const list = await call('search.related', { query: props.query, ...props.place });
      setFound({ key, list });
      setTicked({});
      const offered = list.terms.reduce((n, x) => n + x.forms.length + x.related.length, 0);
      announce(offered === 0 ? t('No related word was found.') : tn(offered, { one: '{count} word is offered. Tick the ones to add.', other: '{count} words are offered. Tick the ones to add.' }));
    } catch (e) {
      const m = toApiError(e).message;
      setError(m);
      announce(m, 'assertive');
    } finally {
      setBusy(false);
    }
  };

  const tick = (term: number, word: string, on: boolean) => {
    const now = ticked[term] ?? [];
    setTicked({ ...ticked, [term]: on ? [...now, word] : now.filter((w) => w !== word) });
  };

  const add = () => {
    if (found === null || stale || count === 0) return;
    const next = widenQuery(props.query, found.list, ticked);
    props.onAdd(next);
    announce(tn(count, { one: 'Added {count} word to the search: {query}', other: 'Added {count} words to the search: {query}' }, { query: next }));
    setFound(null);
    setTicked({});
  };

  const list = found?.list ?? null;
  return (
    <div className="ac-related" data-testid="ac-related">
      <div className="actions">
        <Button onPress={() => void look()} isDisabled={busy} data-testid="ac-related-find">
          {busy ? t('Looking…') : t('Suggest related words')}
        </Button>
      </div>
      {error ? <Notice>{error}</Notice> : null}
      {list ? (
        <div className={`ac-related-found${stale ? ' stale' : ''}`} data-testid="ac-related-found">
          {stale ? (
            <Notice kind="warning">
              <span data-testid="ac-related-stale">{t('The words to find have changed since these were offered. Press Suggest related words again.')}</span>
            </Notice>
          ) : null}
          <p className="help">{t('A word is offered because the documents use it near the same words as the word you search for. That is often a word of like meaning, and sometimes its opposite or a word of the same kind. Nothing is added until you tick it.')}</p>
          {list.terms.map((term, i) => (
            <TermWords key={`${term.from}-${term.term}`} term={term} ticked={ticked[i] ?? []} onTick={(w, on) => tick(i, w, on)} disabled={stale} />
          ))}
          {list.notes.slice(1).map((n) => (
            <p key={n} className="muted">{engineText(n)}</p>
          ))}
          <div className="actions">
            <Button className="primary" onPress={add} isDisabled={stale || count === 0 || props.readOnly} data-testid="ac-related-add">
              {count === 0 ? t('Tick words to add them') : tn(count, { one: 'Add {count} word to the search', other: 'Add {count} words to the search' })}
            </Button>
            {!list.only_or && count > 0 ? <span className="help">{t('Each word goes beside the word it was offered for, joined with OR, so the rest of the search keeps its meaning.')}</span> : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

/** What is offered for one word of the search: its other forms, then the words used in the same places. */
function TermWords(props: { term: RelatedTerm; ticked: string[]; onTick: (word: string, on: boolean) => void; disabled: boolean }) {
  const { term } = props;
  const row = (w: RelatedWord, kind: 'form' | 'related') => (
    <li key={w.word} data-testid="ac-related-word">
      <Checkbox
        isSelected={props.ticked.includes(w.word)}
        onChange={(on) => props.onTick(w.word, on)}
        isDisabled={props.disabled}
        className="check"
        aria-label={kind === 'form' ? t('Add {word}, another form of {term}', { word: w.word, term: term.term }) : t('Add {word}, used like {term}', { word: w.word, term: term.term })}
      >
        <Box />
        <span className="ac-related-word">{w.word}</span>
      </Checkbox>
      <span className="muted">
        {relatedCounts(w, term.term)}
        {w.near.length > 0 ? ` · ${t('both near {words}', { words: w.near.join(', ') })}` : ''}
      </span>
    </li>
  );
  return (
    <section className="ac-related-term" aria-label={t('Words for {term}', { term: term.term })} data-testid="ac-related-term">
      <h4 className="ac-related-head">
        {t('{term}, in {passages}', { term: term.term, passages: tn(term.passages, { one: '{count} passage', other: '{count} passages' }) })}
      </h4>
      {term.forms.length > 0 ? (
        <>
          <p className="ac-related-kind">{t('Other forms the search does not find')}</p>
          <ul className="ac-related-list">{term.forms.map((w) => row(w, 'form'))}</ul>
        </>
      ) : null}
      {term.related.length > 0 ? (
        <>
          <p className="ac-related-kind">{t('Used in the same places, most alike first')}</p>
          <ul className="ac-related-list">{term.related.map((w) => row(w, 'related'))}</ul>
        </>
      ) : null}
      {term.note ? <p className="muted" data-testid="ac-related-note">{engineText(term.note)}</p> : null}
    </section>
  );
}
