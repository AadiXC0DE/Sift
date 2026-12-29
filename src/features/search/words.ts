/** Reads a query the way `src-tauri/src/search/query.rs` does, for what is shown around it. */

export interface Filter {
  /** As it was typed. */
  raw: string;
  start: number;
  end: number;
  not: boolean;
  key: string;
  value: string;
}

const PIECE = /(?:"[^"]*"?|[^\s"()])+/g;
const FILTER = /^(-?)(from|to|cc|subject|label|in|has|is|before|after):(.+)$/is;
const VALUES: Record<string, string[]> = {
  in: ['inbox', 'sent', 'drafts', 'draft', 'archive', 'trash', 'spam', 'junk', 'anywhere'],
  has: ['attachment'],
  is: ['read', 'unread', 'starred', 'muted'],
};

const bare = (text: string) => text.replaceAll('"', '').trim();

function pieces(q: string): (Filter | string)[] {
  return [...q.matchAll(PIECE)].map((m) => {
    const [, not, key, value] = FILTER.exec(m[0]) ?? [];
    const allowed = key && VALUES[key.toLowerCase()];
    if (!key || !bare(value) || (allowed && !allowed.includes(bare(value).toLowerCase()))) return m[0];
    return {
      raw: m[0],
      start: m.index,
      end: m.index + m[0].length,
      not: not === '-',
      key: key.toLowerCase(),
      value: bare(value),
    };
  });
}

/** The filters in a query, like `from:jonas` and `is:unread`. */
export const filtersOf = (q: string): Filter[] => pieces(q).filter((p) => typeof p !== 'string');

export const without = (q: string, f: Filter): string =>
  `${q.slice(0, f.start).trimEnd()} ${q.slice(f.end).trimStart()}`.trim();

const WHAT: Record<string, string> = {
  'is:unread': 'Unread',
  'is:read': 'Read',
  'is:starred': 'Starred',
  'is:muted': 'Muted',
  'has:attachment': 'Has a file',
  'in:anywhere': 'With Trash and Spam',
};
const BEFORE: Record<string, string> = {
  from: 'From',
  to: 'To',
  cc: 'Cc',
  subject: 'Subject',
  label: 'Label',
  in: 'In',
  before: 'Before',
  after: 'Since',
};

/** A day as the parser reads it, or null when it is none. */
export function dayOf(value: string): Date | null {
  const m = /^(\d{4})[-/](\d{1,2})[-/](\d{1,2})$/.exec(value);
  if (!m) return null;
  const day = new Date(+m[1], +m[2] - 1, +m[3]);
  return day.getMonth() === +m[2] - 1 && day.getDate() === +m[3] ? day : null;
}

/** A filter in words: “From jonas”, “Since 1 Mar 2026”. */
export function filterText(f: Filter): string {
  const day = f.key === 'before' || f.key === 'after' ? dayOf(f.value) : null;
  const value = day
    ? day.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
    : f.value;
  const text = WHAT[`${f.key}:${f.value.toLowerCase()}`] ?? `${BEFORE[f.key]} ${value}`;
  return f.not ? `Not ${text[0].toLowerCase()}${text.slice(1)}` : text;
}

/** A day some days ago, as the parser wants it. */
export function daysAgo(days: number, now = new Date()): string {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - days);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

export interface Asked {
  /** What suggestions are wanted for; empty for a filter that was only begun. */
  text: string;
  /** The filter being typed, if one is. */
  key: 'from' | 'to' | 'cc' | 'label' | null;
  /** The part of the query that stays when a suggestion is taken. */
  rest: string;
}

/** What is being typed at the end of the query, or null when that is nothing. */
export function askedFor(q: string): Asked | null {
  const typed = /(?:^|\s)(from|to|cc|label):("[^"]*|[^\s"]*)$/i.exec(q);
  if (typed)
    return {
      key: typed[1].toLowerCase() as Asked['key'],
      text: bare(typed[2]),
      rest: q.slice(0, typed.index).trim(),
    };
  if (/[()]|\bOR\b/.test(q)) return null;
  const all = pieces(q);
  const text = bare(all.filter((p) => typeof p === 'string').join(' '));
  if (!text || text.includes(':')) return null;
  return {
    key: null,
    text,
    rest: all.flatMap((p) => (typeof p === 'string' ? [] : [p.raw])).join(' '),
  };
}

/** The query with a filter put in, ready to be typed on. */
export const withFilter = (rest: string, key: string, value: string): string =>
  `${rest ? `${rest} ` : ''}${key}:${/[\s()]/.test(value) ? `"${value}"` : value} `;

/** Finds the words of a query in a text. Null when it has none. */
export function wordsPattern(q: string): RegExp | null {
  const words = pieces(q).flatMap((p) => {
    if (typeof p !== 'string') return p.key === 'subject' && !p.not ? [p.value] : [];
    return p.startsWith('-') || /^or$/i.test(p) ? [] : [bare(p)];
  });
  const found = [...new Set(words.filter((w) => w.length > 1))].sort((a, b) => b.length - a.length);
  if (!found.length) return null;
  return new RegExp(`(${found.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'gi');
}
