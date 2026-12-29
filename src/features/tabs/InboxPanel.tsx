import { useEffect, useState } from 'react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { toast } from 'sonner';
import type { InboxTab } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { Switch } from '../../ui/Switch';
import { utilities } from '../mail-utilities/ipc';
import { SortingState } from './SortingState';
import { TabEditor } from './TabEditor';
import { useTabs } from './tabsStore';
import '../../styles/tabs.css';

/** Settings → Inbox: how the inbox is divided. */
export function InboxPanel({ accountIds }: { accountIds: string[] }) {
  const split = useSettings((s) => s.settings.splitInbox);
  const { tabs, load, save } = useTabs();
  // A search can be handed over from the command palette.
  const [editing, setEditing] = useState<InboxTab | null>(() => useTabs.getState().draft);
  useEffect(() => {
    useTabs.setState({ draft: null });
    void load();
  }, [load]);

  if (editing) return <TabEditor tab={editing} accountIds={accountIds} onDone={() => setEditing(null)} />;

  const change = (next: InboxTab[]) => void save(next).catch((e) => toast.error(readSiftError(e).message));
  const swap = (at: number, by: 1 | -1) => {
    const next = [...tabs];
    [next[at], next[at + by]] = [next[at + by], next[at]];
    change(next);
  };
  const notify = (tab: InboxTab, on: boolean) =>
    change(tabs.map((t) => (t.id === tab.id ? { ...t, quiet: !on } : t)));
  return (
    <>
      <div className="sift-setting">
        <span>
          Split inbox
          <small>Separate people from notifications and newsletters.</small>
        </span>
        <Switch
          checked={split}
          ariaLabel="Split inbox"
          onChange={(splitInbox) => void useSettings.getState().set({ splitInbox })}
        />
      </div>
      <div className="sift-tabs-own">
        <div>
          Your own tabs
          <small>
            A conversation is in the first tab it fits, and only there. What fits none stays where it was.
          </small>
        </div>
        {tabs.length > 0 && (
          <ul>
            <li aria-hidden="true">
              <span>Notify</span>
            </li>
            {tabs.map((tab, i) => (
              <li key={tab.id}>
                <button onClick={() => setEditing(tab)}>
                  <b>{tab.name}</b>
                  <span>{tab.words ?? tab.query}</span>
                </button>
                <Switch
                  checked={!tab.quiet}
                  ariaLabel={`Notify about mail in ${tab.name}`}
                  onChange={(on) => notify(tab, on)}
                />
                <IconButton
                  size="sm"
                  tip={`Move ${tab.name} up`}
                  disabled={i === 0}
                  onClick={() => swap(i, -1)}
                >
                  <ChevronUp size={15} />
                </IconButton>
                <IconButton
                  size="sm"
                  tip={`Move ${tab.name} down`}
                  disabled={i === tabs.length - 1}
                  onClick={() => swap(i, 1)}
                >
                  <ChevronDown size={15} />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
        {tabs.length > 0 && <Silent />}
        {tabs.some((t) => t.words != null) && <SortingState />}
        <Button onClick={() => setEditing({ id: '', name: '', query: '' })}>New tab</Button>
      </div>
    </>
  );
}

/** Says why the switches do nothing, when all notifications are off. */
function Silent() {
  const [off, setOff] = useState(false);
  useEffect(() => {
    let live = true;
    utilities.notifications_state().then(
      (state) => live && setOff(!state.enabled),
      () => {},
    );
    return () => {
      live = false;
    };
  }, []);
  if (!off) return null;
  return (
    <p>
      Notifications are off, so mail in every tab arrives quietly.{' '}
      <button className="sift-link" onClick={() => useUi.getState().openSettings('Notifications')}>
        Turn them on
      </button>
    </p>
  );
}
