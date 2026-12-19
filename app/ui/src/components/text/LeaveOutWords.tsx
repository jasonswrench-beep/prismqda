import { useEffect, useRef, useState } from 'react';
import { Button, Input, Label, TextField } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { phraseList } from '../../lib/textAnalytics';
import { announce } from '../../state/announce';
import { Tick } from '../Tick';
import { t, tn } from '../../i18n';

/**
 * The words to leave out over and above the common ones: the very general ones, and the person's own. The person's own list can be kept with
 * the project (decision 224), and a kept list fills the field when the page opens, so it need not be typed again.
 */
export function LeaveOutWords(props: { id: string; general?: boolean; onGeneral?: (on: boolean) => void; own: string; onOwn: (text: string) => void }) {
  const [note, setNote] = useState<string | null>(null);
  const filled = useRef(false);
  const { own, onOwn } = props;

  useEffect(() => {
    if (filled.current) return;
    filled.current = true;
    call('dictionary.get', {})
      .then((d) => {
        if (d.leave_out.length > 0 && own.trim() === '') onOwn(d.leave_out.join(', '));
      })
      .catch(() => undefined);
  }, [own, onOwn]);

  const keep = async () => {
    try {
      const r = await call('dictionary.leave_out', { list: phraseList(own) });
      const message =
        r.leave_out.length === 0
          ? t('The project keeps no list of words to leave out now.')
          : t('The project keeps your list ({words}). It fills this field on every page of Text Analytics.', { words: tn(r.leave_out.length, { one: '{count} word or phrase', other: '{count} words and phrases' }) });
      setNote(message);
      announce(message);
    } catch (e) {
      setNote(toApiError(e).message);
    }
  };

  return (
    <>
      {props.onGeneral ? (
        <Tick isSelected={props.general ?? false} onChange={props.onGeneral} testId={`${props.id}-general`}>{t('Leave out very general English words too (will, get, like, just, one, and so on)')}</Tick>
      ) : null}
      <TextField value={own} onChange={onOwn} className="field">
        <Label>{t('Your own words to leave out (separate them with commas)')}</Label>
        <Input data-testid={`${props.id}-own`} />
      </TextField>
      <div className="actions">
        <Button onPress={() => void keep()} data-testid={`${props.id}-keep-own`}>{t('Keep this list with the project')}</Button>
      </div>
      {note ? <p className="help" role="status" data-testid={`${props.id}-keep-note`}>{note}</p> : null}
    </>
  );
}
