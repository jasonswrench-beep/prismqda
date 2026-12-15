// A rule for which cases, checked by the engine: the Statistics page and Codes into variables ask for one.

import { call, toApiError } from '../bridge';
import { num, t } from '../i18n';
import { announce } from '../state/announce';

/** Asks the engine how many cases a rule picks, or why the rule cannot be used. */
export async function checkRule(rule: string, show: (r: { text: string; bad: boolean }) => void): Promise<void> {
  try {
    const r = await call('variable.rule', { formula: rule.trim() });
    const text = r.matched === 0 ? t('The rule picks no cases.') : t('The rule picks {matched} of {total} cases.', { matched: num(r.matched), total: num(r.total) });
    show({ text, bad: r.matched === 0 });
    announce(text);
  } catch (e) {
    const message = toApiError(e).message;
    show({ text: message, bad: true });
    announce(message, 'assertive');
  }
}
