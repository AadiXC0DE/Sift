import React, { useEffect, useState } from 'react';
import { engine } from '../keymap/engine';
import { useKeymapStore } from '../keymap/keymapStore';
import { Kbd } from '../ui/Kbd';

/** The half-typed sequence (`g …`), so a pending chord is never invisible. */
export function SequenceHint() {
  const [seq, setSeq] = useState<string | null>(null);
  useEffect(() => {
    engine.pendingHint = setSeq;
    return () => {
      engine.pendingHint = () => {};
    };
  }, []);
  return seq ? <div className="sift-seq-hint">{seq} …</div> : null;
}

const HINTS: { ids: string[]; label: string }[] = [
  { ids: ['list:focusNext', 'list:focusPrev'], label: 'move' },
  { ids: ['list:archive'], label: 'archive' },
  { ids: ['thread:reply'], label: 'reply' },
  { ids: ['global:compose'], label: 'compose' },
  { ids: ['global:palette'], label: 'anything' },
];
const DISMISSED = 'sift.learn-keys-dismissed';

/** A one-line primer. Dismissing it is remembered for good, not per session. */
export function LearnKeys() {
  const keymap = useKeymapStore((s) => s.keymap);
  const [dismissed, setDismissed] = useState(() => {
    try {
      return localStorage.getItem(DISMISSED) === '1';
    } catch {
      return false;
    }
  });
  if (dismissed) return null;
  return (
    <div className="sift-learn-keys">
      {HINTS.map(({ ids, label }) => {
        const keys = ids.map((id) => keymap[id]?.[0]).filter((k): k is string => !!k);
        return keys.length ? (
          <span key={label}>
            {keys.map((k) => (
              <Kbd key={k}>{k}</Kbd>
            ))}
            {label}
          </span>
        ) : null;
      })}
      <button
        onClick={() => {
          setDismissed(true);
          try {
            localStorage.setItem(DISMISSED, '1');
          } catch {
            /* private storage: hidden for this session only */
          }
        }}
      >
        Dismiss
      </button>
    </div>
  );
}
