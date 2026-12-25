import type { Scope } from './engine';

/**
 * Active keymap scopes, innermost last. The list stays innermost beside an open
 * conversation; keys it does not own fall through to the reader.
 */
export function activeKeyScopes({ threadOpen }: { threadOpen: boolean }): Scope[] {
  return threadOpen ? ['global', 'thread', 'list'] : ['global', 'list'];
}
