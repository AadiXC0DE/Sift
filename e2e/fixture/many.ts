import type { ThreadsPage, ThreadsQuery, ThreadRow } from '../../src/app/ipc/types';

/**
 * `?many=5000`: an inbox that long, for measuring. Its conversations are the
 * seeded ones over and over, each with ids of its own, so opening one costs what
 * it costs in the app. Pages are cut from a finished list: what is measured is
 * the interface, not this stand-in.
 */
const COUNT = Number(new URLSearchParams(window.location.search).get('many') ?? 0);
const MARK = '~';
let rows: ThreadRow[] | null = null;

export const many = (query: ThreadsQuery): boolean => COUNT > 0 && query.view.kind === 'inbox';

export function manyPage(query: ThreadsQuery, read: () => ThreadRow[]): ThreadsPage {
  if (!rows) {
    const seeded = read();
    rows = Array.from({ length: COUNT }, (_, i) => {
      const row = seeded[i % seeded.length];
      return { ...row, id: ownId(i, row.id), lastMessageAt: seeded[0].lastMessageAt - i * 600_000 };
    });
  }
  const from = Number(query.cursor ?? 0);
  const to = from + (query.limit || 100);
  return {
    rows: rows.slice(from, to),
    generation: 1,
    ...(to < rows.length ? { nextCursor: String(to) } : {}),
  };
}

export const ownId = (at: number | string, id: string): string => `${at}${MARK}${id}`;

/** The copy and the seeded id behind an id of this list. */
export function seededId(id: string): { copy: string; id: string } | null {
  const at = id.indexOf(MARK);
  return COUNT > 0 && at > 0 ? { copy: id.slice(0, at), id: id.slice(at + 1) } : null;
}
