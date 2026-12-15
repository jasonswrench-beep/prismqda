import { Input, Label, TextField } from 'react-aria-components';
import { Tick } from '../Tick';
import { t } from '../../i18n';

/** The words to leave out over and above the common ones: the very general ones, and the person's own. */
export function LeaveOutWords(props: { id: string; general: boolean; onGeneral: (on: boolean) => void; own: string; onOwn: (text: string) => void }) {
  return (
    <>
      <Tick isSelected={props.general} onChange={props.onGeneral} testId={`${props.id}-general`}>{t('Leave out very general English words too (will, get, like, just, one, and so on)')}</Tick>
      <TextField value={props.own} onChange={props.onOwn} className="field">
        <Label>{t('Your own words to leave out (separate them with commas)')}</Label>
        <Input data-testid={`${props.id}-own`} />
      </TextField>
    </>
  );
}
