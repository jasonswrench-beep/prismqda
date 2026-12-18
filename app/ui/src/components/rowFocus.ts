// Keeps the keyboard's place in a list whose rows are decided one by one: the review queue, and the AI Assistant's lists.

import { useEffect, useRef, type RefObject } from 'react';

/**
 * Where the focus goes when a row of a list was decided and may have left it: to the row now in its place, or to the heading when none is left.
 * It moves only once the list has been read again and drawn and its buttons can be used; before that the row that is going would take the focus
 * with it. `expect` is called with the row's place as the decision starts, and with no place for an Undo, which goes back to the last one.
 * `arrived` is called when the list has been read again, or when nothing was changed and the list stays as it is.
 */
export function useRowFocus(data: unknown, busy: boolean, rows: string, heading: RefObject<HTMLElement | null>) {
  const at = useRef<number | null>(null);
  const last = useRef(0);
  const fresh = useRef(false);
  useEffect(() => {
    if (at.current === null || !fresh.current || busy) return;
    const all = document.querySelectorAll<HTMLElement>(rows);
    const row = all[Math.min(at.current, all.length - 1)];
    at.current = null;
    (row?.querySelector<HTMLElement>('button:not([disabled])') ?? heading.current)?.focus();
  }, [data, busy, rows, heading]);
  return {
    expect: (place: number = last.current) => {
      at.current = place;
      last.current = place;
      fresh.current = false;
    },
    arrived: () => {
      fresh.current = true;
    },
  };
}
