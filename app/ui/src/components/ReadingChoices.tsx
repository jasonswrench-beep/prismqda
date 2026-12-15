import { Input, Label, Text, TextField } from 'react-aria-components';
import type { SourceType, UnitKind } from '../types';
import { SOURCE_TYPE_LABELS, UNIT_KIND_LABELS } from './common';
import { t } from '../i18n';

const SOURCE_TYPES: SourceType[] = ['document', 'transcript', 'survey', 'social', 'pdf', 'other'];
const UNIT_KINDS: UnitKind[] = ['sentence', 'paragraph', 'speaker_turn', 'survey_response', 'post', 'comment'];

/** How a file is read: what kind of material it is, how it is split, and whose turns are left out. */
export interface Reading {
  sourceType: SourceType | '';
  unitKind: UnitKind | '';
  interviewers: string;
}

/** The engine's words for these choices, with nothing said about a choice that was not made. */
export function readingOptions(r: Reading): { source_type?: SourceType; unit_kind?: UnitKind; interviewers?: string[] } {
  const names = r.interviewers.split(',').map((s) => s.trim()).filter(Boolean);
  return { ...(r.sourceType ? { source_type: r.sourceType } : {}), ...(r.unitKind ? { unit_kind: r.unitKind } : {}), ...(names.length > 0 ? { interviewers: names } : {}) };
}

/** The choices for one file, for the files added from now on, and for every file of a folder. `onDone` is called when a choice is settled. */
export function ReadingChoices({ idPrefix, value, onChange, onDone }: { idPrefix: string; value: Reading; onChange: (change: Partial<Reading>) => void; onDone?: (next: Reading) => void }) {
  const choose = (change: Partial<Reading>) => {
    onChange(change);
    onDone?.({ ...value, ...change });
  };
  return (
    <>
      <div className="field">
        <label htmlFor={`${idPrefix}-type`}>{t('Kind of material')}</label>
        <select id={`${idPrefix}-type`} value={value.sourceType} onChange={(e) => choose({ sourceType: e.target.value as SourceType | '' })}>
          <option value="">{t('Work it out from the file')}</option>
          {SOURCE_TYPES.map((k) => (
            <option key={k} value={k}>
              {SOURCE_TYPE_LABELS[k]}
            </option>
          ))}
        </select>
        <p className="help">{t('Choose Transcript to split a document into speaker turns.')}</p>
      </div>
      <div className="field">
        <label htmlFor={`${idPrefix}-unit`}>{t('Split into units by')}</label>
        <select id={`${idPrefix}-unit`} value={value.unitKind} onChange={(e) => choose({ unitKind: e.target.value as UnitKind | '' })}>
          <option value="">{t('The usual choice for this kind of material')}</option>
          {UNIT_KINDS.map((k) => (
            <option key={k} value={k}>
              {UNIT_KIND_LABELS[k]}
            </option>
          ))}
        </select>
      </div>
      <TextField value={value.interviewers} onChange={(v) => onChange({ interviewers: v })} onBlur={() => onDone?.(value)} className="field">
        <Label>{t('Interviewer names in a transcript')}</Label>
        <Input />
        <Text slot="description">{t('Separate names with commas. Their turns are left out of coding.')}</Text>
      </TextField>
    </>
  );
}
