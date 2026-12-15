// A suggested passage in its place: the words just before, the suggested words picked out (and in them what a search matched), and the words
// just after.

import { pieces } from '../../lib/autocode';
import { rich, t } from '../../i18n';

/** The characters the engine sends on each side; a side that is this long has more text beyond it. */
const CONTEXT = 70;

export function Passage(props: { before: string; text: string; after: string; truncated?: boolean; skipped?: number; marks?: [number, number][]; className?: string; testId?: string }) {
  const before = Array.from(props.before).length >= CONTEXT ? `…${props.before}` : props.before;
  const after = Array.from(props.after).length >= CONTEXT ? `${props.after}…` : props.after;
  // Words shown from the middle are not beside the words before them, nor words cut short beside the words after them.
  const late = (props.skipped ?? 0) > 0;
  const marks = props.marks ?? [];
  return (
    <p className={`ac-passage${props.className ? ` ${props.className}` : ''}`} data-testid={props.testId}>
      {late ? <span className="ac-more">{t('(the passage starts earlier) …')} </span> : null}
      {rich('<span>{before}</span><span2>[suggested words: </span2><mark>{text}</mark>', {
        before: late ? '' : before,
        text: props.text,
        span: (inside) => <span className="ac-context">{inside}</span>,
        span2: (inside) => <span className="visually-hidden">{inside}</span>,
        mark: (inside) => (
          <mark className={`ac-words${marks.length > 0 ? ' has-marks' : ''}`}>
            {marks.length > 0 ? pieces(props.text, marks).map((p, i) => (p.match ? <strong key={i} className="ac-match">{p.text}</strong> : p.text)) : inside}
          </mark>
        ),
      })}
      {props.truncated ? <span className="ac-more">{t('… (this passage is longer than what is shown)')}</span> : null}
      <span className="visually-hidden">]</span>
      {props.truncated ? null : <span className="ac-context">{after}</span>}
    </p>
  );
}
