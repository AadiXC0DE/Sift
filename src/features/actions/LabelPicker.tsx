import { useMemo, useState } from 'react';
import { Command } from 'cmdk';
import { api } from '../../app/ipc/commands';
import { toast } from 'sonner';
import { readSiftError } from '../../lib/siftError';
import { takeTyped } from '../../lib/typeAhead';
import { advanceFrom } from '../thread-list/listCommands';
import { dispatchAction } from './dispatch';
import type { Label } from '../../app/ipc/types';

export function LabelPicker({
  labels,
  selected,
  accountId,
  threadIds,
  mode,
  onDone,
}: {
  labels: Label[];
  selected: string[][];
  accountId: string;
  threadIds: string[];
  mode: 'label' | 'move';
  onDone: () => void;
}) {
  const [q, setQ] = useState(takeTyped);
  const name = q.trim();
  const filtered = useMemo(
    () => labels.filter((l) => l.kind === 'user' && l.name.toLowerCase().includes(name.toLowerCase())),
    [labels, name],
  );
  const apply = (labelId: string) => {
    if (mode === 'move') {
      advanceFrom('move', [{ accountId, threadIds }]);
      void dispatchAction({ accountId, threadIds, action: { kind: 'moveTo', labelId } });
    } else {
      // A label every conversation already has is taken off; otherwise it is
      // added to the ones that lack it.
      const kind = mixed(labelId) === true ? 'removeLabel' : 'addLabel';
      void dispatchAction({ accountId, threadIds, action: { kind, labelId } });
    }
    onDone();
  };
  const create = async () => {
    try {
      apply((await api.labels_create(accountId, name)).id);
    } catch (e) {
      toast.error(readSiftError(e).message);
    }
  };
  const mixed = (id: string) => {
    const has = selected.map((s) => s.includes(id));
    if (has.every(Boolean)) return true;
    if (has.every((x) => !x)) return false;
    return 'mixed' as const;
  };
  return (
    <Command label="Labels" shouldFilter={false} className="sift-when">
      <Command.Input
        value={q}
        onValueChange={setQ}
        autoFocus
        placeholder={mode === 'move' ? 'Move to…' : 'Label as…'}
      />
      <Command.List style={{ maxHeight: 260, overflowY: 'auto' }}>
        {filtered.map((l) => (
          <Command.Item key={l.id} value={l.id} onSelect={() => apply(l.id)} className="sift-menu-row">
            {l.name}
            {mode === 'label' && (
              <input
                type="checkbox"
                tabIndex={-1}
                aria-label={l.name}
                checked={mixed(l.id) === true}
                ref={(el) => {
                  if (el) el.indeterminate = mixed(l.id) === 'mixed';
                }}
                readOnly
              />
            )}
          </Command.Item>
        ))}
        {name && !filtered.some((l) => l.name.toLowerCase() === name.toLowerCase()) && (
          <Command.Item value={`create:${name}`} onSelect={() => void create()} className="sift-menu-row">
            Create “{name}”
          </Command.Item>
        )}
      </Command.List>
    </Command>
  );
}
