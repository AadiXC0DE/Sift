import React, { useMemo, useState } from 'react';
import { Command as Cmdk } from 'cmdk';
import { useKeymapStore } from '../../keymap/keymapStore';
import { useView } from '../../stores/viewStore';
import { useAsk } from '../ai/AskView';
import { useAiConnected } from '../ai/aiStore';
import { Kbd } from '../../ui/Kbd';
import { filterCommands, type Command } from './registry';
// Registers the mail actions; the palette must offer them whoever opened it.
import '../thread-list/listCommands';

const MAX_RESULTS = 40;

export function Palette({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  const keymap = useKeymapStore((s) => s.keymap);
  const query = q.trim();
  const results = useMemo(() => filterCommands(query).slice(0, MAX_RESULTS), [query]);
  // Sections group the unfiltered list; ranked results stay in rank order.
  const sections = useMemo(() => {
    if (query) return [{ name: null, commands: results }];
    const groups = new Map<string, Command[]>();
    for (const c of results) groups.set(c.section, [...(groups.get(c.section) ?? []), c]);
    return [...groups].map(([name, commands]) => ({ name, commands }));
  }, [query, results]);

  const canAsk = useAiConnected();
  // A question reads like one; two words are more likely a command or a search.
  const isQuestion = query.endsWith('?') || query.split(/\s+/).length > 3;
  const askItem = canAsk && query && (
    <Cmdk.Item
      value="ask-mail"
      className="sift-palette-item"
      onSelect={() => run(() => useAsk.getState().ask(query))}
    >
      <span>Ask your mail “{query}”</span>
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
            onValueChange={setQ}
            placeholder={canAsk ? 'Type a command, search or ask…' : 'Type a command or search mail…'}
          />
          <Cmdk.List className="sift-palette-list">
            {isQuestion && askItem}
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
                      onSelect={() => run(c.run)}
                    >
                      <span>{name || c.section === 'App' ? c.title : `${c.section}: ${c.title}`}</span>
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
                onSelect={() => run(() => useView.getState().setView({ kind: 'search', q: query }))}
              >
                <span>Search mail for “{query}”</span>
              </Cmdk.Item>
            )}
            {!isQuestion && askItem}
          </Cmdk.List>
        </Cmdk>
      </div>
    </div>
  );
}
