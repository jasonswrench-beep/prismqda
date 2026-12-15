/**
 * The start of a passage for a list: the words on one line, cut after a whole word and marked with an ellipsis when there is more, so
 * that a cut passage never reads as all that was said.
 */
export function excerpt(text: string, max: number): string {
  const words = text.replace(/\s+/g, ' ').trim();
  const letters = Array.from(words);
  if (letters.length <= max) return words;
  const start = letters.slice(0, max).join('');
  // A word that ends exactly at the limit is whole. Text without spaces (Chinese, a long address) is cut at the limit.
  const space = letters[max] === ' ' ? -1 : start.lastIndexOf(' ');
  return `${(space > start.length / 2 ? start.slice(0, space) : start).trimEnd()}…`;
}
