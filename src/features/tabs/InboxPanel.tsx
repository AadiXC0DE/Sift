import { useEffect, useState } from 'react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { toast } from 'sonner';
import type { InboxTab } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { Switch } from '../../ui/Switch';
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

  const swap = (at: number, by: 1 | -1) => {
    const next = [...tabs];
    [next[at], next[at + by]] = [next[at + by], next[at]];
    save(next).catch((e) => toast.error(readSiftError(e).message));
  };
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
            {tabs.map((tab, i) => (
              <li key={tab.id}>
                <button onClick={() => setEditing(tab)}>
                  <b>{tab.name}</b>
                  <span>{tab.words ?? tab.query}</span>
                </button>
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
        {tabs.some((t) => t.words != null) && <SortingState />}
        <Button onClick={() => setEditing({ id: '', name: '', query: '' })}>New tab</Button>
      </div>
    </>
  );
}
