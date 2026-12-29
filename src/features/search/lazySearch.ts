import { lazyNow } from '../../lib/lazyNow';

/** What only a search needs, loaded once the inbox is there. */
export const SearchPanel = lazyNow(() => import('./SearchPanel').then((m) => m.SearchPanel));
export const SearchLine = lazyNow(() => import('./Results').then((m) => m.SearchLine));
export const NothingFound = lazyNow(() => import('./Results').then((m) => m.NothingFound));
