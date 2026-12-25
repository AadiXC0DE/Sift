import React, { useEffect, useMemo, useState } from 'react';
import { toast } from 'sonner';
import { Button } from '../ui/Button';
import { Kbd } from '../ui/Kbd';
import { Segmented } from '../ui/Segmented';
import { actionCatalog, actionId, type ActionInfo } from './actions';
import { presetNames } from './defaults';
import { combo } from './engine';
import { formatShortcut } from './format';
import { findConflict, useKeymapStore } from './keymapStore';

const MODIFIER_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta', 'AltGraph', 'Dead', 'Process']);
const titles = new Map(actionCatalog.map((a) => [actionId(a), a.title]));

/** Every shortcut by section. `editable` adds remapping (Settings). */
export function ShortcutList({ editable = false }: { editable?: boolean }) {
  const { keymap, overrides, preset, setPreset, bind, reset } = useKeymapStore();
  const [q, setQ] = useState('');
  const [listening, setListening] = useState<string | null>(null);

  const sections = useMemo(() => {
    const query = q.trim().toLowerCase();
    const out = new Map<string, ActionInfo[]>();
    for (const a of actionCatalog) {
      const keys = (keymap[actionId(a)] ?? []).map(formatShortcut).join(' ');
      if (query && !`${a.title} ${keys}`.toLowerCase().includes(query)) continue;
      out.set(a.section, [...(out.get(a.section) ?? []), a]);
    }
    return [...out];
  }, [q, keymap]);

  const save = (work: Promise<void>) => void work.catch(() => toast.error('Could not save the shortcut'));

  // One press is recorded and applied; Escape cancels, Backspace clears.
  useEffect(() => {
    if (!listening) return;
    const onKey = (e: KeyboardEvent) => {
      if (MODIFIER_KEYS.has(e.key)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setListening(null);
      if (e.key === 'Escape') return;
      if (e.key === 'Backspace') return save(bind(listening, []));
      const key = combo(e);
      const loser = findConflict(useKeymapStore.getState().keymap, listening, key);
      save(bind(listening, [key]));
      if (loser) toast(`${formatShortcut(key)} no longer does “${titles.get(loser)}”`);
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [listening, bind]);

  return (
    <div>
      {editable && (
        <div className="sift-shortcut-row" style={{ marginBottom: 10 }}>
          <span>Start from</span>
          <Segmented value={preset} onChange={(v) => save(setPreset(v))} options={presetNames} />
          <Button
            size="sm"
            variant="ghost"
            disabled={!Object.keys(overrides).length}
            onClick={() => save(reset())}
          >
            Reset all
          </Button>
        </div>
      )}
      <input
        value={q}
        onChange={(e) => setQ(e.target.value)}
        placeholder="Find a shortcut or key"
        aria-label="Find a shortcut or key"
        className="sift-field"
      />
      {sections.map(([name, actions]) => (
        <section key={name}>
          <h3 className="sift-shortcut-section">{name}</h3>
          {actions.map((a) => {
            const id = actionId(a);
            const keys = keymap[id] ?? [];
            return (
              <div key={id} className="sift-shortcut-row">
                <span>{a.title}</span>
                {editable && overrides[id] && (
                  <Button size="sm" variant="ghost" onClick={() => save(reset(id))}>
                    Reset
                  </Button>
                )}
                {!editable && keys.map((k) => <Kbd key={k}>{k}</Kbd>)}
                {editable && (
                  <button
                    className="sift-key-capture"
                    data-listening={listening === id || undefined}
                    aria-label={`Change shortcut for ${a.title}`}
                    onClick={() => setListening(listening === id ? null : id)}
                  >
                    {listening === id ? 'Press a key…' : keys.map(formatShortcut).join('  or  ') || 'None'}
                  </button>
                )}
              </div>
            );
          })}
        </section>
      ))}
      {!sections.length && <p style={{ fontSize: 13, color: 'var(--fg-3)' }}>No shortcut matches “{q}”.</p>}
    </div>
  );
}
