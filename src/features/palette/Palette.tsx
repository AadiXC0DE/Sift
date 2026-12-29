import React, { useLayoutEffect, useMemo, useState } from 'react';
import { Command as Cmdk } from 'cmdk';
import { MessageCircleQuestion, Search, type LucideIcon } from 'lucide-react';
import { useKeymapStore } from '../../keymap/keymapStore';
import { searchFor } from '../../stores/searchStore';
import { useView } from '../../stores/viewStore';
import { takeTyped } from '../../lib/typeAhead';
import { askMail } from '../search/answerStore';
import { aiName, useAi } from '../ai/aiStore';
import { useAiRun } from '../ai/useAiRun';
import { useAccounts } from '../../stores/accountsStore';
import { describeRule } from '../rules/wish';
import { WishPlan } from './WishPlan';
import { perform, write, type Change } from './wish';
import { Kbd } from '../../ui/Kbd';
import { commandIcon } from './icons';
import { matchPieces } from './match';
import { recentCommands, rememberCommand } from './recent';
import { filterCommands, type Command } from './registry';
import '../../styles/palette.css';
// Registers the mail actions; the palette must offer them whoever opened it.
import '../thread-list/listCommands';

const MAX_RESULTS = 40;
const RECENT = 'Recent';

function Name({ text, query }: { text: string; query: string }) {
  return (
    <span className="sift-palette-name">
      {matchPieces(text, query).map((p, i) => (p.hit ? <mark key={i}>{p.text}</mark> : p.text))}
    </span>
  );
}

function Icon({ of: Glyph }: { of: LucideIcon }) {
  return <Glyph size={16} strokeWidth={1.75} aria-hidden="true" />;
}

export function Palette({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  useLayoutEffect(() => {
    // Taken here and not while updating, which React may do twice.
    const typed = takeTyped();
    if (typed) setQ((text) => typed + text);
  }, []);
  const keymap = useKeymapStore((s) => s.keymap);
  const query = q.trim();
  const all = useMemo(() => filterCommands(query), [query]);
  const results = useMemo(() => all.slice(0, MAX_RESULTS), [all]);
  // Sections group the unfiltered list; ranked results stay in rank order.
  const sections = useMemo(() => {
    if (query) return [{ name: null, commands: results }];
    const recent = recentCommands().flatMap((id) => all.find((c) => c.id === id) ?? []);
    const groups = new Map<string, Command[]>();
    if (recent.length) groups.set(RECENT, recent);
    for (const c of results)
      if (!recent.includes(c)) groups.set(c.section, [...(groups.get(c.section) ?? []), c]);
    return [...groups].map(([name, commands]) => ({ name, commands }));
  }, [query, all, results]);

  const provider = useAi((s) => s.status?.provider);
  // Two words are more likely a command or a search; a sentence is a wish.
  // One that is part of a command's name word for word is that command.
  const isCommand = results.some((c) => c.title.toLowerCase().includes(query.toLowerCase()));
  const isSentence = !isCommand && (query.endsWith('?') || query.split(/\s+/).length > 2);
  const wish = useAiRun();
  const [change, setChange] = useState<Change | null>(null);
  const [active, setActive] = useState('');
  const understand = async () => {
    // A question needs no working out.
    if (query.endsWith('?')) return run(() => askMail(query));
    const { accounts, included } = useAccounts.getState();
    const { accountScope, openThread } = useView.getState();
    const accountIds =
      accountScope === 'all'
        ? accounts.filter((a) => included[a.id] !== false).map((a) => a.id)
        : [accountScope];
    const output = await wish.start({ kind: 'act', accountIds, wish: query, reading: openThread != null });
    const plan = output?.plan;
    if (!plan) return;
    if (plan.kind === 'answer') run(() => askMail(query));
    else if (plan.kind === 'find') run(() => searchFor(plan.search));
    else if (plan.kind === 'write') run(() => write(plan, accountIds));
    else if (plan.kind === 'rule') run(() => describeRule(query));
    // “This” is in front of the user, and one key takes it back.
    else if (plan.open) run(() => perform(plan));
    else setChange(plan);
  };
  const type = (text: string) => {
    setQ(text);
    setChange(null);
    wish.reset();
  };
  const wishItem = provider && query && (
    <Cmdk.Item value="wish" className="sift-palette-item" onSelect={() => void understand()}>
      <Icon of={MessageCircleQuestion} />
      <span className="sift-palette-name">{query}</span>
      <small>with {aiName(provider)}</small>
    </Cmdk.Item>
  );

  const run = (action: () => void | Promise<void>) => {
    // Close first: a command may open the next surface, which must end up on top.
    onClose();
    void action();
  };

  return (
    <div className="sift-palette-scrim" onClick={onClose}>
      <div
        className="sift-palette"
        role="dialog"
        aria-label="Command palette"
        onClick={(e) => e.stopPropagation()}
      >
        <Cmdk
          label="Command palette"
          shouldFilter={false}
          loop
          // Enter has to mean what is on screen now, not the line it replaced.
          value={change ? 'do-it' : active}
          onValueChange={setActive}
          onKeyDown={(e) => {
            // The key that opened the palette also closes it.
            if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
              e.preventDefault();
              onClose();
            }
          }}
        >
          <Cmdk.Input
            autoFocus
            value={q}
            onValueChange={type}
            placeholder={provider ? 'Search, ask, or say what to do' : 'Type a command or search mail…'}
          />
          <Cmdk.List className="sift-palette-list">
            {wish.state !== 'idle' ? (
              <WishPlan
                run={wish}
                change={change}
                onRetry={() => void understand()}
                onDo={() => change && run(() => perform(change))}
              />
            ) : (
              <>
                {isSentence && wishItem}
                {sections.map(({ name, commands }) => (
                  <React.Fragment key={name ?? 'results'}>
                    {name && <div className="sift-palette-section">{name}</div>}
                    {commands.map((c) => {
                      const key = c.binding && keymap[c.binding]?.[0];
                      return (
                        <Cmdk.Item
                          key={c.id}
                          value={c.id}
                          className="sift-palette-item"
                          onSelect={() => {
                            rememberCommand(c.id);
                            run(c.run);
                          }}
                        >
                          <Icon of={commandIcon(c)} />
                          <Name
                            text={
                              (name && name !== RECENT) || c.section === 'App' || c.section === 'Go to'
                                ? c.title
                                : `${c.section}: ${c.title}`
                            }
                            query={query}
                          />
                          {key && <Kbd>{key}</Kbd>}
                        </Cmdk.Item>
                      );
                    })}
                  </React.Fragment>
                ))}
                {query && (
                  <Cmdk.Item
                    value="search-mail"
                    className="sift-palette-item"
                    onSelect={() => run(() => searchFor(query))}
                  >
                    <Icon of={Search} />
                    <span className="sift-palette-name">Search mail for “{query}”</span>
                  </Cmdk.Item>
                )}
                {!isSentence && wishItem}
              </>
            )}
          </Cmdk.List>
          <footer className="sift-palette-keys" aria-hidden="true">
            <span>
              <Kbd>↑</Kbd>
              <Kbd>↓</Kbd> choose
            </span>
            <span>
              <Kbd>↵</Kbd> run
            </span>
            <span>
              <Kbd>esc</Kbd> close
            </span>
          </footer>
        </Cmdk>
      </div>
    </div>
  );
}
