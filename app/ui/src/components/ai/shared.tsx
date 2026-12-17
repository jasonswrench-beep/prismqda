// Parts that the tabs of the AI Assistant share: which documents, the exact text of a packet with its copy button, and the form an answer is
// pasted into.

import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Button, Radio, RadioGroup } from 'react-aria-components';
import type { AiScope } from '../../lib/ai';
import { setAi } from '../../state/actions';
import { announce } from '../../state/announce';
import { useApp } from '../../state/app';
import { Notice } from '../common';
import { CheckPicker } from '../explore/shared';
import { t } from '../../i18n';

export function Box() {
  return (
    <div className="box" aria-hidden="true">
      <svg viewBox="0 0 18 18" width="14" height="14" focusable="false">
        <polyline points="1 9 7 14 15 4" fill="none" stroke="currentColor" strokeWidth="2.4" />
      </svg>
    </div>
  );
}

/**
 * Where the focus goes when a row of a list was decided and may have left it: to the row now in its place, or to the heading when none is left.
 * It moves only once the list has been read again and drawn and its buttons can be used; before that the row that is going would take the focus
 * with it. `expect` is called with the row's place as the decision starts, `arrived` when the list has been read again.
 */
export function useRowFocus(data: unknown, busy: boolean, rows: string, heading: RefObject<HTMLElement | null>) {
  const at = useRef<number | null>(null);
  const fresh = useRef(false);
  useEffect(() => {
    if (at.current === null || !fresh.current || busy) return;
    const all = document.querySelectorAll<HTMLElement>(rows);
    const row = all[Math.min(at.current, all.length - 1)];
    at.current = null;
    (row?.querySelector<HTMLElement>('button:not([disabled])') ?? heading.current)?.focus();
  }, [data, busy, rows, heading]);
  return {
    expect: (place: number) => {
      at.current = place;
      fresh.current = false;
    },
    arrived: () => {
      fresh.current = true;
    },
    forget: () => {
      at.current = null;
    },
  };
}

/** Every document, some of them, or the documents of one case. */
export function ScopeFields(props: { value: AiScope; onChange: (patch: Partial<AiScope>) => void; idPrefix: string }) {
  const { value, onChange, idPrefix } = props;
  const sources = useApp((s) => s.sources);
  const cases = useApp((s) => s.cases);
  const choices = sources.map((s) => ({ id: s.id, label: s.do_not_share ? t('{name} (do not share)', { name: s.name }) : s.name }));
  return (
    <>
      <RadioGroup value={value.scope} onChange={(v) => onChange({ scope: v as AiScope['scope'] })} className="field ac-radios ac-inline" aria-label={t('Which documents')}>
        <Radio value="all" className="react-aria-Radio">
          <span>{t('Every document')}</span>
        </Radio>
        <Radio value="documents" className="react-aria-Radio">
          <span>{t('Documents I choose')}</span>
        </Radio>
        <Radio value="case" className="react-aria-Radio">
          <span>{t('The documents of one case')}</span>
        </Radio>
      </RadioGroup>
      {value.scope === 'documents' ? (
        <div className="field">
          <CheckPicker noun="documents" label={t('Documents to send')} choices={choices} value={value.sourceIds} onChange={(ids) => onChange({ sourceIds: ids })} none={t('Choose documents')} testId={`${idPrefix}-documents`} />
        </div>
      ) : null}
      {value.scope === 'case' ? (
        <div className="field">
          <label htmlFor={`${idPrefix}-case`}>{t('Case')}</label>
          <select id={`${idPrefix}-case`} value={value.caseId === null ? '' : String(value.caseId)} onChange={(e) => onChange({ caseId: e.target.value === '' ? null : Number(e.target.value) })}>
            <option value="">{t('Choose a case…')}</option>
            {cases.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </div>
      ) : null}
    </>
  );
}

/** The exact text of a packet, and a button that copies it. Give it the run as its key, so that a new packet is not said to be copied. */
export function PacketText(props: { prompt: string; idPrefix: string; children?: ReactNode }) {
  const { prompt, idPrefix } = props;
  const [copied, setCopied] = useState(false);
  const textRef = useRef<HTMLTextAreaElement>(null);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(prompt);
      setCopied(true);
      announce(t('The packet was copied. Nothing has left your computer yet.'));
    } catch {
      textRef.current?.focus();
      textRef.current?.select();
      announce(t('The packet could not be copied for you. It is selected: press Control and C to copy it.'), 'assertive');
    }
  };
  return (
    <>
      <p className="ai-reassure" data-testid={`${idPrefix}-nothing-sent`}>{t('Nothing has left your computer. This text is only here and in your project’s record of the run. When you paste it into a chatbot, that service receives it under its own terms, so check them if your documents are sensitive.')}</p>
      <div className="field">
        <label htmlFor={`${idPrefix}-packet-text`}>{t('The exact text to take to a chatbot')}</label>
        <textarea id={`${idPrefix}-packet-text`} ref={textRef} className="ai-text" readOnly rows={14} value={prompt} data-testid={`${idPrefix}-packet-text`} />
      </div>
      <div className="actions">
        <Button className="primary" onPress={() => void copy()} data-testid={`${idPrefix}-copy`}>
          {copied ? t('Copied') : t('Copy the packet')}
        </Button>
        {props.children}
      </div>
    </>
  );
}

/** Where an answer is pasted: the model that gave it, and its whole reply. */
export function AnswerForm(props: {
  idPrefix: string;
  help: string;
  model: string;
  answer: string;
  onChange: (patch: { model?: string; answer?: string }) => void;
  onSend: () => void;
  sendLabel: string;
  sending: boolean;
  disabled: boolean;
  error: string | null;
}) {
  const { idPrefix, model, answer } = props;
  const wanted = useApp((s) => s.ai.focusAnswer);
  const modelRef = useRef<HTMLInputElement>(null);
  // Adding another answer takes away the button that was pressed, so the focus goes to the first thing to fill in.
  useEffect(() => {
    if (!wanted) return;
    modelRef.current?.focus();
    setAi({ focusAnswer: false });
  }, [wanted]);
  return (
    <>
      <p className="help">{props.help}</p>
      <div className="field">
        <label htmlFor={`${idPrefix}-model`}>{t('Which model gave this answer')}</label>
        <input ref={modelRef} id={`${idPrefix}-model`} type="text" value={model} onChange={(e) => props.onChange({ model: e.target.value })} autoComplete="off" aria-describedby={`${idPrefix}-model-help`} />
        <span id={`${idPrefix}-model-help`} className="help">{t('For example the chatbot’s name and version. It is kept with the run so you can say which model suggested what.')}</span>
      </div>
      <div className="field">
        <label htmlFor={`${idPrefix}-answer`}>{t('The model’s answer')}</label>
        <textarea id={`${idPrefix}-answer`} className="ai-text" rows={10} value={answer} onChange={(e) => props.onChange({ answer: e.target.value })} spellCheck={false} />
      </div>
      <div className="actions">
        <Button className="primary" onPress={props.onSend} isDisabled={props.disabled || model.trim() === '' || answer.trim() === ''} data-testid={`${idPrefix}-send`}>
          {props.sending ? t('Checking…') : props.sendLabel}
        </Button>
      </div>
      {props.error ? <Notice>{props.error}</Notice> : null}
    </>
  );
}
