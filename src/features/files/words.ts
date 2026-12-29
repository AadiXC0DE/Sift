import { decodeRfc2047 } from '../../lib/rfc2047';
import type { MailFile } from './ipc';

export const fileKey = (f: MailFile): string => `${f.accountId}/${f.messageId}/${f.attachmentId}`;

/** “December”, or “December 2025” when that is not this year. */
export function monthName(at: number, now: number): string {
  const date = new Date(at);
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric';
  return date.toLocaleDateString(undefined, { month: 'long', year });
}

/** A long name is cut before its ending, which says what the file is. */
export function splitName(name: string): [string, string] {
  const dot = name.lastIndexOf('.');
  return dot > 0 && name.length - dot <= 6 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
}

/** What stands on the tile: the ending, when it is short enough to be read. */
export function tileText(name: string): string {
  const ending = splitName(name)[1].slice(1);
  return /^[a-z0-9]{2,4}$/i.test(ending) ? ending.toUpperCase() : '';
}

export function whoText(f: Pick<MailFile, 'people' | 'sent'>): string {
  const [first, ...others] = f.people.map((p) => decodeRfc2047(p.n?.trim() || p.e));
  if (!first) return f.sent ? 'Sent by you' : 'Unknown sender';
  const more = others.length ? ` and ${others.length} more` : '';
  return f.sent ? `To ${first}${more}` : `${first}${more}`;
}

export type Line = { heading: string } | { file: MailFile; index: number };

/** The files under the months they came in, as one flat list. */
export function byMonth(files: MailFile[], now: number): Line[] {
  const lines: Line[] = [];
  let month = '';
  files.forEach((file, index) => {
    const own = monthName(file.at, now);
    if (own !== month) lines.push({ heading: (month = own) });
    lines.push({ file, index });
  });
  return lines;
}
