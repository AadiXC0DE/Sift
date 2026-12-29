import React, { useEffect } from 'react';
import { SearchX, X } from 'lucide-react';
import { searchFor, startServerSearch } from '../../stores/searchStore';
import { EmptyState } from '../../ui/EmptyState';
import { dayOf, filterText, filtersOf, without, wordsPattern } from './words';
import '../../styles/search.css';

/** Above the results: how many there are, and the filters, each of which can be taken out. */
export function SearchLine({
  q,
  count,
  more,
  waiting,
  gmail,
  onMark,
}: {
  q: string;
  count: number;
  more: boolean;
  waiting: boolean;
  /** These came from Gmail, not from the mail on this computer. */
  gmail: boolean;
  /** Takes what marks the found words in a row. */
  onMark: (mark: ((text: string) => React.ReactNode) | null) => void;
}) {
  useEffect(() => {
    const pattern = wordsPattern(q);
    onMark(pattern && ((text) => text.split(pattern).map((t, i) => (i % 2 ? <mark key={i}>{t}</mark> : t))));
  }, [q, onMark]);
  const one = count === 1 && !more;
  return (
    <div className="sift-search-line">
      <span role="status" className="num">
        {!waiting &&
          count > 0 &&
          `${count}${more ? '+' : ''} ${one ? 'conversation' : 'conversations'}${gmail ? ' in Gmail' : ''}`}
      </span>
      <div>
        {filtersOf(q).map((f) => (
          <button
            key={f.start}
            type="button"
            title={`Remove ${f.raw}`}
            aria-label={`Remove filter: ${filterText(f)}`}
            onClick={() => {
              const rest = without(q, f);
              if (rest) searchFor(rest);
              else document.dispatchEvent(new CustomEvent('sift:leave-search'));
            }}
          >
            <span>{filterText(f)}</span>
            <X size={12} aria-hidden />
          </button>
        ))}
      </div>
      {!gmail && !waiting && count > 0 && (
        <button type="button" className="sift-search-gmail" onClick={startServerSearch}>
          Search Gmail
        </button>
      )}
    </div>
  );
}

/** Nothing matches: why that may be, and what else can be tried. */
export function NothingFound({ q, gmail }: { q: string; gmail: boolean }) {
  const filters = filtersOf(q);
  const badDate = filters.find((f) => (f.key === 'before' || f.key === 'after') && !dayOf(f.value));
  const narrow = filters.filter((f) => f.key !== 'in' && f !== badDate && without(q, f)).slice(0, 2);
  const sub = badDate
    ? `“${badDate.value}” is not a date. Write it like 2026-03-01.`
    : gmail
      ? 'Check the spelling, or try fewer words.'
      : 'Sift looked through the mail on this computer. Gmail may have more.';
  return (
    <div className="sift-search-none">
      <EmptyState icon={<SearchX size={20} />} line={`Nothing found for “${q}”`} sub={sub} />
      {!badDate && (
        <div>
          {!gmail && (
            <button type="button" className="sift-chip-btn" onClick={startServerSearch}>
              Search Gmail
            </button>
          )}
          {narrow.map((f) => (
            <button
              key={f.start}
              type="button"
              className="sift-chip-btn"
              onClick={() => searchFor(without(q, f))}
            >
              Without “{filterText(f)}”
            </button>
          ))}
          {!filters.some((f) => f.key === 'in') && (
            <button type="button" className="sift-chip-btn" onClick={() => searchFor(`${q} in:anywhere`)}>
              Look in Trash and Spam too
            </button>
          )}
        </div>
      )}
    </div>
  );
}
