import { useEffect, useState } from 'react';
import { Button } from 'react-aria-components';
import { call, toApiError } from '../bridge';
import { bumpData } from '../state/actions';
import { announce } from '../state/announce';
import { useApp } from '../state/app';
import type { CodebookIssue, TemplateState } from '../types';
import { Notice } from './common';
import { Tick } from './Tick';
import { t, tn } from '../i18n';
import { engineText } from '../i18n/engine';

/**
 * The phases of the method the project follows, for a project made from a method template: what each phase is for, questions to write
 * memos about, and a checklist to tick off. The checklist is the person's own record; nothing is locked or unlocked by it.
 */
export function MethodPhases() {
  const method = useApp((s) => s.project?.method_template);
  const readOnly = useApp((s) => s.project?.read_only ?? false);
  const version = useApp((s) => s.dataVersion);
  const [state, setState] = useState<TemplateState | null>(null);
  const [issues, setIssues] = useState<CodebookIssue[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const follows = !!method && method !== 'free';
  useEffect(() => {
    if (!follows) return;
    let live = true;
    call('template.state', {})
      .then((s) => live && setState(s))
      .catch((e) => live && setError(toApiError(e).message));
    return () => {
      live = false;
    };
  }, [follows, method, version]);

  if (!follows) return null;
  if (!state) return error ? <Notice>{error}</Notice> : null;

  const run = async (job: () => Promise<TemplateState>, said: string) => {
    try {
      setState(await job());
      setError(null);
      bumpData();
      announce(said);
    } catch (e) {
      const m = toApiError(e).message;
      setError(m);
      announce(m, 'assertive');
    }
  };
  const check = async () => {
    try {
      const found = await call('template.check', {});
      setIssues(found);
      announce(found.length === 0 ? t('The codebook has what the method asks for.') : tn(found.length, { one: '{count} thing is missing from the codebook.', other: '{count} things are missing from the codebook.' }));
    } catch (e) {
      setError(toApiError(e).message);
    }
  };
  const rules = state.template.rules;
  const asksOfCodes = rules.require_definition || rules.require_inclusion_exclusion || rules.require_anchor;

  return (
    <section className="bk-dash-panel bk-phases" aria-labelledby="h-phases" data-testid="method-phases">
      <h3 id="h-phases">{t('Phases of {method}', { method: engineText(state.template.name) })}</h3>
      <p className="muted bk-dash-sub">{t('A checklist to keep your own place in the method. Nothing is switched on or off by it, and you can go back to any phase.')}</p>
      {error ? <Notice>{error}</Notice> : null}
      {state.template.notes.map((n) => (
        <p key={n} className="help">{engineText(n)}</p>
      ))}
      <ol>
        {state.phases.map((p) => {
          const done = p.items.filter((i) => i.done).length;
          const current = p.id === state.current_phase;
          return (
            <li key={p.id}>
              <details open={current} data-testid={`phase-${p.id}`}>
                <summary>
                  <strong>{engineText(p.title)}</strong>{' '}
                  <span className="muted">
                    {current ? t('(current phase, {done} of {count} done)', { done, count: p.items.length }) : t('({done} of {count} done)', { done, count: p.items.length })}
                  </span>
                </summary>
                <p>{engineText(p.goal)}</p>
                {p.items.length > 0 ? (
                  <div role="group" aria-label={t('Checklist of {phase}', { phase: engineText(p.title) })}>
                    {p.items.map((item, i) => (
                      <Tick key={i} isSelected={item.done} isDisabled={readOnly} testId={`phase-${p.id}-${i}`} onChange={(on) => void run(() => call('template.tick', { phase: p.id, item: i, done: on }), on ? t('Ticked: {item}.', { item: engineText(item.text) }) : t('Unticked: {item}.', { item: engineText(item.text) }))}>
                        {engineText(item.text)}
                      </Tick>
                    ))}
                  </div>
                ) : null}
                {p.memo_prompts.length > 0 ? (
                  <>
                    <p>{t('Questions to write memos about:')}</p>
                    <ul>
                      {p.memo_prompts.map((q) => (
                        <li key={q}>{engineText(q)}</li>
                      ))}
                    </ul>
                  </>
                ) : null}
                {current || readOnly ? null : (
                  <div className="actions">
                    <Button onPress={() => void run(() => call('template.move', { phase: p.id }), t('{phase} is the current phase.', { phase: engineText(p.title) }))}>{t('Make this the current phase')}</Button>
                  </div>
                )}
              </details>
            </li>
          );
        })}
      </ol>
      {asksOfCodes ? (
        <div data-testid="method-check">
          <div className="actions">
            <Button onPress={() => void check()}>{t('Check the codebook against the method')}</Button>
          </div>
          {issues && issues.length === 0 ? <p>{t('The codebook has what the method asks for.')}</p> : null}
          {issues && issues.length > 0 ? (
            <ul>
              {issues.map((x, i) => (
                <li key={i}>
                  <strong>{x.name}</strong>: {engineText(x.problem)}
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
