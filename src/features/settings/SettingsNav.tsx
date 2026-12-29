import React, { useRef, useState } from 'react';
import { Search } from 'lucide-react';
import type { SettingsTab } from '../../stores/uiStore';
import { SETTINGS_GROUPS, sectionIcons } from './sections';
import { findSettings } from './settingsIndex';

const ORDER = SETTINGS_GROUPS.flatMap((g) => g.tabs);

/** The sections in their groups, or what was found when something is typed. */
export function SettingsNav({
  tab,
  onTab,
  onFind,
}: {
  tab: SettingsTab;
  onTab: (tab: SettingsTab) => void;
  /** Go to one setting on its page. */
  onFind: (tab: SettingsTab, at: string) => void;
}) {
  const [q, setQ] = useState('');
  const root = useRef<HTMLElement>(null);
  const found = findSettings(q, ORDER);
  const searching = q.trim() !== '';

  const pick = (entry: (typeof found)[number]) => {
    setQ('');
    if (entry.page) onTab(entry.tab);
    else onFind(entry.tab, entry.at ?? entry.name);
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape' && q) {
      // The first Escape is about the search, the next one about the dialog.
      e.preventDefault();
      e.stopPropagation();
      setQ('');
      root.current?.querySelector('input')?.focus();
      return;
    }
    if (e.key === 'Enter' && e.target instanceof HTMLInputElement) {
      e.preventDefault();
      if (found[0]) pick(found[0]);
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const stops = [...(root.current?.querySelectorAll<HTMLElement>('input, button') ?? [])];
    const next = stops[stops.indexOf(e.target as HTMLElement) + (e.key === 'ArrowDown' ? 1 : -1)];
    if (!next) return;
    e.preventDefault();
    next.focus();
  };

  return (
    <nav aria-label="Settings" ref={root} onKeyDown={onKeyDown}>
      <label className="sift-settings-search">
        <Search size={14} aria-hidden="true" />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Find a setting"
          aria-label="Find a setting"
          spellCheck={false}
        />
      </label>
      {searching ? (
        <div role="group" aria-label="Settings found">
          {found.map((entry, i) => {
            const Icon = sectionIcons[entry.tab];
            return (
              <button key={i} className="sift-settings-hit" onClick={() => pick(entry)}>
                <Icon size={16} strokeWidth={1.75} aria-hidden="true" />
                <span>
                  {entry.name}
                  {!entry.page && <small>{entry.tab}</small>}
                </span>
              </button>
            );
          })}
          {!found.length && <p role="status">No setting matches “{q.trim()}”.</p>}
        </div>
      ) : (
        SETTINGS_GROUPS.map((group) => (
          <div key={group.name} role="group" aria-label={group.name}>
            <h3>{group.name}</h3>
            {group.tabs.map((t) => {
              const Icon = sectionIcons[t];
              return (
                <button
                  key={t}
                  className="sift-nav-row"
                  aria-current={tab === t ? 'page' : undefined}
                  onClick={() => onTab(t)}
                >
                  <Icon size={16} strokeWidth={1.75} aria-hidden="true" />
                  <span>{t}</span>
                </button>
              );
            })}
          </div>
        ))
      )}
    </nav>
  );
}
