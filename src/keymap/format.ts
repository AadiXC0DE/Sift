import { isMac } from '../lib/platform';

/**
 * Bindings are stored in one platform-neutral notation, where `⌘` is the
 * primary modifier: Command on macOS and Ctrl everywhere else. These helpers
 * turn that notation into what the user's keyboard actually says.
 */
const PC_MODIFIERS: Record<string, string> = { '⌘': 'Ctrl', '⌃': 'Ctrl', '⌥': 'Alt', '⇧': 'Shift' };
const PC_KEYS: Record<string, string> = {
  '↩': 'Enter',
  '↵': 'Enter',
  '⌫': 'Backspace',
  del: 'Delete',
  esc: 'Esc',
  space: 'Space',
};

function formatChord(chord: string): string {
  if (isMac()) return chord.length > 1 ? chord.replace(/[a-z]$/, (c) => c.toUpperCase()) : chord;
  const parts: string[] = [];
  let rest = chord;
  while (rest.length > 1 && PC_MODIFIERS[rest[0]]) {
    parts.push(PC_MODIFIERS[rest[0]]);
    rest = rest.slice(1);
  }
  const key = PC_KEYS[rest] ?? (parts.length && rest.length === 1 ? rest.toUpperCase() : rest);
  return [...parts, key].join('+');
}

/** `⌘⇧a` → `⌘⇧A` on macOS, `Ctrl+Shift+A` elsewhere. Sequences keep their space. */
export function formatShortcut(key: string): string {
  if (key === 'esc') return 'Esc';
  return key.split(' ').map(formatChord).join(' ');
}

/** `Attach` + `⌘⇧A` → `Attach (⌘⇧A)`, in the platform's own notation. */
export function withShortcut(label: string, key: string | undefined): string {
  return key ? `${label} (${formatShortcut(key)})` : label;
}
