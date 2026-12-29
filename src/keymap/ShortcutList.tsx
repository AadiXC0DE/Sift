import { useMemo, useState } from 'react';
import { toast } from 'sonner';
import { Button } from '../ui/Button';
import { Kbd } from '../ui/Kbd';
import { actionCatalog, actionId, type ActionInfo } from './actions';
import { formatShortcut } from './format';
import { KeyCapture } from './KeyCapture';
import { useKeymapStore } from './keymapStore';
import { PresetPicker } from './PresetPicker';

/** Every shortcut by section. `editable` adds remapping (Settings). */
export function ShortcutList({ editable = false }: { editable?: boolean }) {
  const { keymap, overrides, reset } = useKeymapStore();
  const [q, setQ] = useState('');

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

  return (
    <div>
      {editable && <PresetPicker />}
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
                {editable && <KeyCapture id={id} title={a.title} />}
              </div>
            );
          })}
        </section>
      ))}
      {!sections.length && <p style={{ fontSize: 13, color: 'var(--fg-3)' }}>No shortcut matches “{q}”.</p>}
    </div>
  );
}
