import React, { useMemo, useState } from 'react';
import type { GestureTarget } from '../../app/ipc/types';
import { advanceFrom, groupTargets } from '../thread-list/listCommands';
import { useSettings } from '../../stores/settingsStore';
import { snoozeTargets, unsnoozeTargets } from './snoozeActions';
import { formatWhen, parseWhen, snoozePresets } from './when';

/** Snooze choices for any set of conversations, from the list or the reader. */
export function SnoozeMenu({
  targets,
  snoozed = false,
  onDone,
}: {
  targets: GestureTarget[];
  /** The target is already snoozed, so Unsnooze is offered as well. */
  snoozed?: boolean;
  onDone: () => void;
}) {
  const [text, setText] = useState('');
  const wakeUnread = useSettings((s) => s.settings.wakeSnoozedUnread);
  const presets = useMemo(() => snoozePresets(new Date()), []);
  const typed = parseWhen(text);

  const go = (at: number) => {
    advanceFrom('snooze', groupTargets(targets));
    void snoozeTargets(targets, at, formatWhen(at));
    onDone();
  };

  return (
    <div className="sift-when">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (typed) go(typed);
        }}
      >
        <input
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Try “fri 3pm” or “2 days”"
          aria-label="Snooze until"
          aria-invalid={text !== '' && !typed}
        />
      </form>
      {text ? (
        <button className="sift-menu-row" disabled={!typed} onClick={() => typed && go(typed)}>
          {typed ? `Snooze until ${formatWhen(typed)}` : 'Not a time Sift understands'}
        </button>
      ) : (
        presets.map((p) => (
          <button key={p.label} className="sift-menu-row" onClick={() => go(p.at)}>
            {p.label}
            <span>{formatWhen(p.at)}</span>
          </button>
        ))
      )}
      {snoozed && (
        <button
          className="sift-menu-row"
          onClick={() => {
            void unsnoozeTargets(targets);
            onDone();
          }}
        >
          Unsnooze
        </button>
      )}
      <p>Comes back {wakeUnread ? 'unread' : 'read'} while Sift is running and online.</p>
    </div>
  );
}
