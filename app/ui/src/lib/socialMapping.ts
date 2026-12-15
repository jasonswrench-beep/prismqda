// A table of posts or comments, one row each: what each column is, and the mapping the engine wants.

import type { SocialMapping, TablePreview } from '../types';
import { t } from '../i18n';

export type SocialRole = 'unused' | 'text' | 'id' | 'reply_to' | 'thread' | 'author' | 'author_role' | 'time' | 'likes';

export type SocialChoices = Record<string, SocialRole>;

export const SOCIAL_ROLES: SocialRole[] = ['unused', 'text', 'id', 'reply_to', 'thread', 'author', 'author_role', 'time', 'likes'];

export const SOCIAL_ROLE_LABELS: Record<SocialRole, string> = {
  get unused() { return t('Leave out'); },
  get text() { return t('Words of the post or comment'); },
  get id() { return t('ID of the post or comment'); },
  get reply_to() { return t('ID of the one it replies to'); },
  get thread() { return t('Thread (one document for each)'); },
  get author() { return t('Who wrote it'); },
  get author_role() { return t('Role of who wrote it'); },
  get time() { return t('When it was written'); },
  get likes() { return t('Likes or votes'); },
};

/** The names each kind of column usually has, in the order they are looked for. */
const NAMES: [SocialRole, RegExp][] = [
  ['reply_to', /^(parent(_?(id|comment|comment_id|post|post_id))?|reply_?to(_?id)?|in_?reply_?to.*|replies_?to)$/],
  ['thread', /^(thread(_?id)?|video(_?id)?|submission(_?id)?|conversation(_?id)?|topic(_?id)?|link_id|question_?id)$/],
  ['id', /^(id|(comment|post|message|answer|reply)_?id|cid)$/],
  ['text', /^(text|body|comment|content|message|post|comment_?text|post_?text|answer)$/],
  ['author_role', /^(author_?role|role|flair)$/],
  ['author', /^(author(_?name)?|user(_?name)?|display_?name|screen_?name|handle)$/],
  ['time', /^(time|date|timestamp|created(_?(at|utc|on))?|published(_?at)?|posted(_?(at|on))?|date_?(posted|written))$/],
  ['likes', /^(likes?|like_?count|votes?|score|upvotes?|ups|points|reactions?)$/],
];

/** A first guess from the names of the columns; the longest text is the words when no name says so. */
export function socialChoicesFromTable(table: TablePreview): SocialChoices {
  const out: SocialChoices = {};
  const taken = new Set<SocialRole>();
  for (const col of table.columns) out[col.name] = 'unused';
  for (const [role, pattern] of NAMES) {
    const found = table.columns.find((c) => out[c.name] === 'unused' && pattern.test(c.name.trim().toLowerCase().replace(/[\s-]+/g, '_')));
    if (found) {
      out[found.name] = role;
      taken.add(role);
    }
  }
  if (!taken.has('text')) {
    const free = table.columns.filter((c) => out[c.name] === 'unused' && c.looks_like === 'text' && c.mean_words >= 4).sort((a, b) => b.mean_words - a.mean_words);
    if (free.length > 0) out[free[0].name] = 'text';
  }
  return out;
}

/** Sets one column's role. Each role belongs to one column, so a new one replaces the old. */
export function setSocialRole(choices: SocialChoices, column: string, role: SocialRole): SocialChoices {
  const next: SocialChoices = {};
  for (const [name, r] of Object.entries(choices)) next[name] = role !== 'unused' && r === role ? 'unused' : r;
  next[column] = role;
  return next;
}

/** Plain words about what is wrong with the choices, or null if the engine can be asked. */
export function validateSocial(choices: SocialChoices): string | null {
  const roles = Object.values(choices);
  if (!roles.includes('text')) return t('Choose the column that holds the words of each post or comment.');
  if (roles.includes('reply_to') && !roles.includes('id')) return t('To keep the replies, also choose the column that holds the ID of each post or comment.');
  return null;
}

export function socialMappingFrom(choices: SocialChoices): SocialMapping {
  const of = (role: SocialRole) => Object.entries(choices).find(([, r]) => r === role)?.[0] ?? null;
  return {
    id_column: of('id') ?? '',
    text_column: of('text') ?? '',
    parent_column: of('reply_to'),
    author_column: of('author'),
    author_role_column: of('author_role'),
    timestamp_column: of('time'),
    container_column: of('thread'),
    likes_column: of('likes'),
  };
}
