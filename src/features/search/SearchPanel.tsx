import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  CalendarDays,
  CalendarRange,
  Clock,
  File,
  Image,
  Mail,
  Paperclip,
  Star,
  Tag,
  User,
  X,
} from 'lucide-react';
import type { Contact } from '../../app/ipc/types';
import { api } from '../../app/ipc/commands';
import { formatRowDate } from '../../lib/dates';
import { plainName } from '../../lib/fileKind';
import { labelColor, labelInk } from '../../lib/labelColor';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useAccounts } from '../../stores/accountsStore';
import { useLabels } from '../../stores/labelsStore';
import { readRecent, writeRecent } from '../../stores/searchStore';
import { useSettings } from '../../stores/settingsStore';
import { useView } from '../../stores/viewStore';
import { Avatar } from '../../ui/Avatar';
import { listFiles, type MailFile } from '../files/ipc';
import { fileKey, splitName, tileText, whoText } from '../files/words';
import { isMine } from '../people/personStore';
import { openMessage } from '../thread-view/showMessage';
import { askedFor, daysAgo, withFilter, wordsPattern, type Asked } from './words';
import '../../styles/search.css';

interface Props {
  query: string;
  input: HTMLInputElement;
  /** The field passes its keys here first. True: the panel has used it. */
  keys: React.RefObject<((e: React.KeyboardEvent) => boolean) | null>;
  /** The option the keys are at, or null while there is nothing to show. */
  onPop: (pop: { active?: string } | null) => void;
  /** Put a query in the field, and search for it unless it is only begun. */
  onQuery: (query: string, begun?: boolean) => void;
  onClose: () => void;
}

interface Option {
  id: string;
  run: () => void;
  remove?: () => void;
}

const PANEL_ID = 'sift-search-panel';
const PEOPLE = 3;
const FILES = 3;

export function SearchPanel({ query, input, keys, onPop, onQuery, onClose }: Props) {
  const scope = useView((s) => s.accountScope);
  const searching = useView((s) => s.view.kind === 'search');
  const accountKey = (scope === 'all' ? useAccounts.getState().includedIds() : [scope]).join('\n');
  const labels = useLabels((s) => s.labels);
  const chosen = useSettings((s) => s.settings.labelColors);
  const [recent, setRecent] = useState(readRecent);
  const [active, setActive] = useState<string | null>(null);
  const blank = !query.trim();
  const asked = useMemo(() => (blank ? null : askedFor(query)), [query, blank]);
  const { people, files } = useMatches(asked, accountKey);

  const mark = useMemo(() => {
    const pattern = asked?.text ? wordsPattern(asked.text) : null;
    return (text: string) =>
      pattern ? text.split(pattern).map((t, i) => (i % 2 ? <strong key={i}>{t}</strong> : t)) : text;
  }, [asked?.text]);

  const foundLabels = useMemo(() => {
    if (!asked || (asked.key ? asked.key !== 'label' : asked.text.length < 2)) return [];
    const ids = accountKey.split('\n');
    const text = asked.text.toLowerCase();
    const names = new Set<string>();
    return Object.values(labels)
      .filter((l) => l.kind === 'user' && ids.includes(l.account_id) && l.name.toLowerCase().includes(text))
      .sort((a, b) => a.name.localeCompare(b.name))
      .filter((l) => !names.has(l.name) && names.add(l.name))
      .slice(0, asked.key ? 6 : 2);
  }, [asked, labels, accountKey]);

  const keep = (next: string[]) => {
    writeRecent(next);
    setRecent(next);
  };
  const filters = [
    { name: 'From…', icon: User, query: 'from:', begun: true },
    { name: 'Has a file', icon: Paperclip, query: 'has:attachment ' },
    { name: 'Unread', icon: Mail, query: 'is:unread ' },
    { name: 'Starred', icon: Star, query: 'is:starred ' },
    { name: 'Last 7 days', icon: CalendarDays, query: `after:${daysAgo(7)} ` },
    { name: 'Last 30 days', icon: CalendarRange, query: `after:${daysAgo(30)} ` },
  ];
  const take = (key: string, value: string) => () => onQuery(withFilter(asked?.rest ?? '', key, value));

  const options: Option[] = blank
    ? [
        ...filters.map((f) => ({ id: `filter-${f.query}`, run: () => onQuery(f.query, f.begun) })),
        ...recent.map((q) => ({
          id: `recent-${q}`,
          run: () => onQuery(q),
          remove: () => keep(recent.filter((x) => x !== q)),
        })),
        ...(recent.length ? [{ id: 'clear', run: () => keep([]) }] : []),
      ]
    : [
        ...people.map((p) => ({ id: `person-${p.email}`, run: take(asked?.key ?? 'from', p.email) })),
        ...foundLabels.map((l) => ({ id: `label-${l.name}`, run: take('label', l.name) })),
        ...files.map((f) => ({
          id: `file-${fileKey(f)}`,
          run: () => {
            onClose();
            openMessage(f);
          },
        })),
      ];
  const shown = options.length > 0;
  const at = options.findIndex((o) => o.id === active);
  const activeId = at < 0 ? undefined : `${PANEL_ID}-${at}`;

  useEffect(() => onPop(shown ? { active: activeId } : null), [shown, activeId, onPop]);
  useEffect(() => () => onPop(null), [onPop]);
  // Another text has other suggestions; Enter then searches again.
  useEffect(() => setActive(null), [query]);
  useEffect(() => {
    if (activeId) document.getElementById(activeId)?.scrollIntoView({ block: 'nearest' });
  }, [activeId]);

  useLayoutEffect(() => {
    keys.current = (e) => {
      if (!shown || e.nativeEvent.isComposing) return false;
      const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
      if (step) {
        // Past either end is the field itself.
        const next = at < 0 && step < 0 ? options.length - 1 : at + step;
        setActive(options[next]?.id ?? null);
      } else if (e.key === 'Enter' && at >= 0) options[at].run();
      else if (e.key === 'Delete' && options[at]?.remove) {
        setActive([options[at + 1], options[at - 1]].find((o) => o?.remove)?.id ?? null);
        options[at].remove?.();
      } else return false;
      e.preventDefault();
      return true;
    };
    return () => {
      keys.current = null;
    };
  });

  const [place, setPlace] = useState<React.CSSProperties | null>(null);
  useLayoutEffect(() => {
    // Under the count and the filters of a search, which stay in reach.
    const measure = () => {
      const bar = (input.parentElement ?? input).getBoundingClientRect();
      setPlace({
        top: bar.bottom - 3 + (searching && !blank ? 34 : 0),
        left: bar.left + 8,
        width: Math.min(bar.width - 16, 520),
      });
    };
    measure();
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [input, searching, blank]);

  if (!shown || !place) return null;

  const option = (id: string, className: string, children: React.ReactNode, title?: string) => (
    <div
      key={id}
      id={`${PANEL_ID}-${options.findIndex((o) => o.id === id)}`}
      role="option"
      aria-selected={id === active}
      className={className}
      title={title}
      onMouseMove={() => id !== active && setActive(id)}
      onClick={() => options.find((o) => o.id === id)?.run()}
    >
      {children}
    </div>
  );

  return createPortal(
    <div
      className="sift-search-panel"
      style={place}
      // The field keeps the focus, whatever is clicked here.
      onMouseDown={(e) => e.preventDefault()}
      onMouseLeave={() => setActive(null)}
    >
      <div role="listbox" id={PANEL_ID} aria-label="Search suggestions">
        {blank && (
          <div role="group" aria-label="Filters" className="sift-search-filters">
            {filters.map((f) =>
              option(
                `filter-${f.query}`,
                'sift-search-filter',
                <>
                  <f.icon size={14} aria-hidden /> {f.name}
                </>,
              ),
            )}
          </div>
        )}
        {blank && recent.length > 0 && (
          <div role="group" aria-label="Recent searches">
            <p aria-hidden>Recent</p>
            {recent.map((q) =>
              option(
                `recent-${q}`,
                'sift-search-row',
                <>
                  <i>
                    <Clock size={15} aria-hidden />
                  </i>
                  <span>{q}</span>
                  {/* For the pointer; Delete does the same for the keys. */}
                  <span
                    aria-hidden
                    className="sift-search-remove"
                    title="Remove (Del)"
                    onClick={(e) => {
                      e.stopPropagation();
                      keep(recent.filter((x) => x !== q));
                    }}
                  >
                    <X size={14} />
                  </span>
                </>,
              ),
            )}
            {option('clear', 'sift-search-row sift-search-clear', 'Clear recent searches')}
          </div>
        )}
        {people.map((p) => {
          const name = decodeRfc2047(p.name?.trim() || '');
          const word = asked?.key === 'to' ? 'Mail to ' : asked?.key === 'cc' ? 'Copied to ' : 'Mail from ';
          return option(
            `person-${p.email}`,
            'sift-search-row',
            <>
              <Avatar email={p.email} name={name} size={24} />
              <span>
                {word}
                {mark(name || p.email)}
              </span>
              {name && <small>{mark(p.email)}</small>}
            </>,
            p.email,
          );
        })}
        {foundLabels.map((l) =>
          option(
            `label-${l.name}`,
            'sift-search-row',
            <>
              <i style={{ color: labelInk(labelColor(l, chosen)) }}>
                <Tag size={15} aria-hidden />
              </i>
              <span>{mark(l.name)}</span>
              <small>Label</small>
            </>,
          ),
        )}
        {files.map((f) => {
          const name = plainName(decodeRfc2047(f.name || 'Unnamed file'));
          const [stem, ending] = splitName(name);
          return option(
            `file-${fileKey(f)}`,
            'sift-search-row sift-search-has-tile',
            <>
              <i data-kind={f.kind} aria-hidden>
                {f.kind === 'picture' ? <Image size={13} /> : tileText(name) || <File size={13} />}
              </i>
              <span className="sift-search-file">
                <span>{mark(stem)}</span>
                {ending}
              </span>
              <small>
                {whoText(f)}, {formatRowDate(f.at)}
              </small>
            </>,
            name,
          );
        })}
      </div>
      <span className="sr-only" role="status">
        {blank ? '' : `${options.length} ${options.length === 1 ? 'suggestion' : 'suggestions'}`}
      </span>
    </div>,
    document.body,
  );
}

const NONE = { people: [] as Contact[], files: [] as MailFile[] };

/** People and files for what is typed. The old ones stay until the new ones are there. */
function useMatches(asked: Asked | null, accountKey: string) {
  const [found, setFound] = useState(NONE);
  const key = asked?.key ?? null;
  const text = asked?.text;
  const newest = useRef(0);
  useEffect(() => {
    const own = ++newest.current;
    const long = text !== undefined && text.length > 1;
    const wantsFiles = key === null && long;
    if (text === undefined || key === 'label' || (key === null && !long)) {
      setFound(NONE);
      return;
    }
    const ids = accountKey.split('\n').filter(Boolean);
    const timer = setTimeout(() => {
      const limit = key ? 6 : PEOPLE;
      const people = Promise.all(ids.map((id) => api.contacts_suggest(id, text, limit + 2).catch(() => [])));
      const files = wantsFiles
        ? listFiles({ accountIds: ids, kind: null, text, after: null }).catch(() => null)
        : null;
      // Both at once, so that nothing moves under the pointer.
      void Promise.all([people, files]).then(([lists, page]) => {
        if (own !== newest.current) return;
        const seen = new Set<string>();
        setFound({
          people: lists
            .flat()
            .filter((p) => !isMine(p.email) && !seen.has(p.email) && seen.add(p.email))
            .sort((a, b) => b.useCount - a.useCount)
            .slice(0, limit),
          files: (page?.files ?? []).slice(0, FILES),
        });
      });
    }, 40);
    return () => clearTimeout(timer);
  }, [key, text, accountKey]);
  return found;
}
