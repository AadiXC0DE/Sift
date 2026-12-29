import { useMemo, useState } from 'react';
import { toast } from 'sonner';
import { Button } from '../ui/Button';
import { Kbd } from '../ui/Kbd';
import { Segmented } from '../ui/Segmented';
import { presetNames, type PresetName } from './defaults';
import { presetChanges, useKeymapStore } from './keymapStore';

const nameOf = (preset: PresetName) => presetNames.find((p) => p.value === preset)?.label ?? preset;

function Keys({ keys }: { keys: string[] }) {
  return keys.length ? keys.map((k) => <Kbd key={k}>{k}</Kbd>) : <small>No key</small>;
}

/** The keys of another mail app. What that changes is shown before it happens. */
export function PresetPicker() {
  const { keymap, overrides, preset, setPreset, reset, restore } = useKeymapStore();
  const [chosen, setChosen] = useState<PresetName | null>(null);
  const changes = useMemo(
    () => (chosen ? presetChanges(keymap, overrides, chosen) : []),
    [chosen, keymap, overrides],
  );

  const failed = () => void toast.error('Could not save the shortcuts');
  const change = (work: Promise<void>, done: string) => {
    const before = { preset, overrides };
    setChosen(null);
    void work.then(
      () =>
        void toast(done, {
          action: { label: 'Undo', onClick: () => void restore(before).catch(failed) },
        }),
      failed,
    );
  };
  const choose = (next: PresetName) => setChosen(next === preset ? null : next);

  return (
    <div className="sift-preset">
      <div className="sift-shortcut-row">
        <span>Start from</span>
        <Segmented value={chosen ?? preset} onChange={choose} options={presetNames} />
        <Button
          size="sm"
          variant="ghost"
          disabled={!Object.keys(overrides).some((id) => !id.startsWith('global:own-'))}
          onClick={() => change(reset(), 'Shortcuts reset')}
        >
          Reset all
        </Button>
      </div>
      {chosen && (
        <section className="sift-preset-changes" aria-label={`What ${nameOf(chosen)} keys change`}>
          <header>
            <span role="status">
              {changes.length
                ? `${changes.length} ${changes.length === 1 ? 'action gets' : 'actions get'} other keys`
                : 'No key changes'}
            </span>
            <Button size="sm" variant="ghost" onClick={() => setChosen(null)}>
              Cancel
            </Button>
            <Button
              size="sm"
              variant="primary"
              onClick={() => change(setPreset(chosen), `${nameOf(chosen)} keys are on`)}
            >
              Use {nameOf(chosen)} keys
            </Button>
          </header>
          <ul>
            {changes.map((c) => (
              <li key={c.id}>
                <span>{c.title}</span>
                <span className="sift-preset-before">
                  <Keys keys={c.before} />
                </span>
                <span aria-hidden="true">→</span>
                <span className="sr-only">becomes</span>
                <span>
                  <Keys keys={c.after} />
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
