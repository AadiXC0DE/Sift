import { useEffect, useState } from 'react';
import { toast } from 'sonner';
import { actionCatalog, actionId } from './actions';
import { combo } from './engine';
import { formatShortcut } from './format';
import { findConflict, useKeymapStore } from './keymapStore';

const MODIFIER_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta', 'AltGraph', 'Dead', 'Process']);
const titles = new Map(actionCatalog.map((a) => [actionId(a), a.title]));

/**
 * Shows the keys of one action and records a new one. One press is recorded
 * and applied; Escape cancels, Backspace clears.
 */
export function KeyCapture({ id, title }: { id: string; title: string }) {
  const keys = useKeymapStore((s) => s.keymap[id]) ?? [];
  const bind = useKeymapStore((s) => s.bind);
  const [listening, setListening] = useState(false);
  useEffect(() => {
    if (!listening) return;
    const save = (next: string[]) =>
      void bind(id, next).catch(() => toast.error('Could not save the shortcut'));
    const onKey = (e: KeyboardEvent) => {
      if (MODIFIER_KEYS.has(e.key)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setListening(false);
      if (e.key === 'Escape') return;
      if (e.key === 'Backspace') return save([]);
      const key = combo(e);
      const loser = findConflict(useKeymapStore.getState().keymap, id, key);
      save([key]);
      if (loser) toast(`${formatShortcut(key)} no longer does “${titles.get(loser) ?? 'your other action'}”`);
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [listening, bind, id]);
  return (
    <button
      type="button"
      className="sift-key-capture"
      data-listening={listening || undefined}
      aria-label={`Change shortcut for ${title}`}
      onClick={() => setListening((on) => !on)}
      onBlur={() => setListening(false)}
    >
      {listening ? 'Press a key…' : keys.map(formatShortcut).join('  or  ') || 'None'}
    </button>
  );
}
