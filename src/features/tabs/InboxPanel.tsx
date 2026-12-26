import { useEffect, useState } from 'react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { InboxTab } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { Switch } from '../../ui/Switch';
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
                  <span>{tab.query}</span>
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
        <Button onClick={() => setEditing({ id: '', name: '', query: '' })}>New tab</Button>
      </div>
    </>
  );
}

const EXAMPLES = ['from:acme.com', 'subject:invoice', 'label:Travel', 'has:attachment'];

function TabEditor({ tab, accountIds, onDone }: { tab: InboxTab; accountIds: string[]; onDone: () => void }) {
  const { tabs, save } = useTabs();
  const [name, setName] = useState(tab.name);
  const [query, setQuery] = useState(tab.query);
  const [error, setError] = useState<string | null>(null);
  const count = useCount(accountIds, query);
  const commit = async (next: InboxTab[]) => {
    try {
      await save(next);
      onDone();
    } catch (e) {
      setError(readSiftError(e).message);
    }
  };
  return (
    <form
      className="sift-form"
      onSubmit={(e) => {
        e.preventDefault();
        const next = { id: tab.id || crypto.randomUUID(), name, query };
        void commit(tab.id ? tabs.map((t) => (t.id === tab.id ? next : t)) : [...tabs, next]);
      }}
    >
      <label>
        Name
        <input
          className="sift-field"
          autoFocus
          maxLength={24}
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Clients"
        />
      </label>
      <label>
        What belongs in it
        <input
          className="sift-field"
          spellCheck={false}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setError(null);
          }}
          placeholder="from:acme.com OR from:globex.com"
        />
      </label>
      <p>
        The same words as in the search field, such as {EXAMPLES.slice(0, -1).join(', ')} or {EXAMPLES.at(-1)}
        . Put OR between two that both count.
      </p>
      {count && !error && <p role="status">{count}</p>}
      {error && <p role="alert">{error}</p>}
      <div>
        {tab.id && (
          <Button
            type="button"
            variant="ghost"
            onClick={() => void commit(tabs.filter((t) => t.id !== tab.id))}
          >
            Delete
          </Button>
        )}
        <span />
        <Button type="button" onClick={onDone}>
          Cancel
        </Button>
        <Button type="submit" variant="primary">
          Save tab
        </Button>
      </div>
    </form>
  );
}

/** What the tab would show, a moment after the last key. */
function useCount(accountIds: string[], query: string): string | null {
  const [text, setText] = useState<string | null>(null);
  const accounts = accountIds.join(',');
  useEffect(() => {
    if (!query.trim()) return setText(null);
    let live = true;
    const wait = setTimeout(() => {
      api.tabs_count(accounts ? accounts.split(',') : [], query).then(
        (n) => live && setText(`${n === 1 ? '1 conversation' : `${n} conversations`} in your inbox now.`),
        (e) => live && setText(readSiftError(e).message),
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [accounts, query]);
  return text;
}
