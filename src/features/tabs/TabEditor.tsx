import { useEffect, useState } from 'react';
import { api } from '../../app/ipc/commands';
import type { InboxTab } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Segmented } from '../../ui/Segmented';
import { aiName, useAi } from '../ai/aiStore';
import { ConnectFirst } from '../ai/ConnectFirst';
import { TryIt, useTrial } from './InWords';
import { sorting } from './ipc';
import { useTabs } from './tabsStore';

const EXAMPLES = ['from:acme.com', 'subject:invoice', 'label:Travel', 'has:attachment'];

export function TabEditor({
  tab,
  accountIds,
  onDone,
}: {
  tab: InboxTab;
  accountIds: string[];
  onDone: () => void;
}) {
  const { tabs, save } = useTabs();
  const provider = useAi((s) => s.status?.provider ?? null);
  const [name, setName] = useState(tab.name);
  const [by, setBy] = useState<'search' | 'words'>(tab.words == null ? 'search' : 'words');
  const [query, setQuery] = useState(tab.query);
  const [words, setWords] = useState(tab.words ?? '');
  const [id] = useState(() => tab.id || crypto.randomUUID());
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const trial = useTrial();
  const count = useCount(accountIds, by === 'search' ? query : '');
  const inWords = { id, name, query: '', words: words.trim(), quiet: tab.quiet };

  const commit = async (change: Promise<void>) => {
    setSaving(true);
    try {
      await change;
      onDone();
    } catch (e) {
      setError(readSiftError(e).message);
      setSaving(false);
    }
  };
  const submit = () => {
    if (by === 'words') {
      const saved = sorting.save(inWords, trial.known).then((tabs) => useTabs.setState({ tabs }));
      return commit(saved);
    }
    const next = { id, name, query, quiet: tab.quiet };
    return commit(save(tab.id ? tabs.map((t) => (t.id === id ? next : t)) : [...tabs, next]));
  };
  // A tab that is there already can be renamed or deleted without an AI.
  const unconnected = by === 'words' && !provider;
  return (
    <form
      className="sift-form"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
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
          placeholder={by === 'words' ? 'Investors' : 'Clients'}
        />
      </label>
      <section className="sift-tab-what">
        <header>
          <label htmlFor="sift-tab-what">What belongs in it</label>
          <Segmented
            value={by}
            onChange={(next) => {
              setBy(next);
              setError(null);
            }}
            options={[
              { value: 'search', label: 'By search' },
              { value: 'words', label: 'In words' },
            ]}
          />
        </header>
        {by === 'search' ? (
          <input
            id="sift-tab-what"
            className="sift-field"
            spellCheck={false}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setError(null);
            }}
            placeholder="from:acme.com OR from:globex.com"
          />
        ) : (
          (provider || tab.words != null) && (
            <textarea
              id="sift-tab-what"
              className="sift-field"
              rows={2}
              maxLength={300}
              value={words}
              onChange={(e) => {
                setWords(e.target.value);
                setError(null);
                trial.outdate();
              }}
              placeholder="Anybody who wants to invest in us or asks for a pitch deck"
            />
          )
        )}
        {unconnected && <ConnectFirst to="sort mail by what it is about" />}
      </section>
      {by === 'search' && (
        <p>
          The same words as in the search field, such as {EXAMPLES.slice(0, -1).join(', ')} or{' '}
          {EXAMPLES.at(-1)}. Put OR between two that both count.
        </p>
      )}
      {by === 'words' && provider && (
        <TryIt
          trial={trial}
          name={name}
          ai={aiName(provider)}
          disabled={!words.trim()}
          onTry={() => void trial.start(inWords)}
        />
      )}
      {count && !error && <p role="status">{count}</p>}
      {by === 'words' && provider && (
        <p>
          When you save this, {aiName(provider)} gets new mail in your inbox as it arrives, to decide what
          belongs here: the sender, the subject and the first 400 characters, at most 500 messages a day.
          Accounts you turned AI off for are left out.
        </p>
      )}
      {error && <p role="alert">{error}</p>}
      <div>
        {tab.id && (
          <Button
            type="button"
            variant="ghost"
            onClick={() => void commit(save(tabs.filter((t) => t.id !== tab.id)))}
          >
            Delete
          </Button>
        )}
        <span />
        <Button type="button" onClick={onDone}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" disabled={saving || (unconnected && tab.words == null)}>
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
