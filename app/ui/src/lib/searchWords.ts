// What the search box of Retrieved Segments understands: the same way of writing a search as Ctrl+K, as far as a list of rows can follow it.
// Plain words are looked for anywhere, also inside longer words. A phrase in quotation marks is looked for as it is written, * stands for
// any letters and ? for one letter of a whole word, and AND, OR, and NOT (in capitals) combine them. NEAR, parentheses, and /patterns/ are
// for the text search only.

export interface Term {
  find: (hay: string) => boolean;
  not: boolean;
}

const escape = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

function term(text: string, quoted: boolean, not: boolean): Term {
  const wild = text.includes('*') || /\?(?=[\p{L}\p{N}])/u.test(text);
  if (!quoted && !wild) {
    const plain = text.toLowerCase();
    return { find: (hay) => hay.includes(plain), not };
  }
  const words = text.trim().split(/\s+/).map((w) => [...w].map((c) => (c === '*' ? '[\\p{L}\\p{N}_]*' : c === '?' && wild ? '[\\p{L}\\p{N}_]' : escape(c))).join(''));
  const re = new RegExp(`(?<![\\p{L}\\p{N}_])${words.join('\\s+')}(?![\\p{L}\\p{N}_])`, 'iu');
  return { find: (hay) => re.test(hay), not };
}

/** The search as groups of terms: a row matches when it satisfies every term of any one group. No group means nothing was typed. */
export function readSearch(query: string): Term[][] {
  const groups: Term[][] = [[]];
  let not = false;
  // A quotation mark that is not closed yet (the person is still typing) reaches to the end.
  for (const m of query.matchAll(/"([^"]*)(?:"|$)|([^\s"]+)/g)) {
    const quoted = m[1] !== undefined;
    const text = quoted ? m[1] : m[2];
    if (text.trim() === '') continue;
    if (!quoted && text === 'AND') continue;
    if (!quoted && text === 'OR') {
      groups.push([]);
      not = false;
      continue;
    }
    if (!quoted && text === 'NOT') {
      not = true;
      continue;
    }
    groups[groups.length - 1].push(term(text, quoted, not));
    not = false;
  }
  return groups.filter((g) => g.length > 0);
}

/** True when the text satisfies the search. Capitals do not matter. */
export function satisfies(groups: readonly Term[][], text: string): boolean {
  if (groups.length === 0) return true;
  const hay = text.toLowerCase();
  return groups.some((g) => g.every((x) => x.find(hay) !== x.not));
}
