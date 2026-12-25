import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import { SearchInput } from './SearchInput';
import { startAnswer, useSearch } from '../../stores/searchStore';
import { useView } from '../../stores/viewStore';
import type { SearchOrigin } from '../../stores/searchStore';

function captureOrigin(): SearchOrigin {
  return {
    view: useView.getState().view,
    accountScope: useView.getState().accountScope,
    anchorKey: null,
    anchorOffset: 0,
    focusedKey: null,
  };
}

function restoreOrigin(origin: SearchOrigin) {
  if (useView.getState().accountScope !== origin.accountScope) {
    useView.getState().setScope(origin.accountScope);
  }
  useView.getState().setView(origin.view);
}

beforeEach(() => {
  vi.useFakeTimers();
  useView.setState({ view: { kind: 'inbox' }, accountScope: 'all', openThread: null });
  useSearch.setState({
    query: '',
    scope: 'local',
    results: [],
    cursor: undefined,
    loading: false,
    error: null,
    origin: null,
  });
});

afterEach(() => {
  vi.useRealTimers();
});

describe('SearchInput mailbox navigation', () => {
  it('discards the query and origin when the mailbox changes away from search', () => {
    render(<SearchInput captureOrigin={captureOrigin} restoreOrigin={restoreOrigin} />);
    const input = screen.getByLabelText('Search');

    fireEvent.change(input, { target: { value: 'invoice' } });
    act(() => {
      vi.advanceTimersByTime(60);
    });
    expect(useView.getState().view).toEqual({ kind: 'search', q: 'invoice' });
    expect(useSearch.getState().origin).not.toBeNull();

    // Sidebar navigation to Sent: the search is over, not suspended.
    act(() => {
      useView.getState().setView({ kind: 'sent' });
    });

    expect((screen.getByLabelText('Search') as HTMLInputElement).value).toBe('');
    expect(useSearch.getState().origin).toBeNull();
  });

  it('Escape with no origin falls back to the inbox instead of stranding an empty search', () => {
    act(() => {
      useView.getState().setView({ kind: 'search', q: 'invoice' });
    });
    render(<SearchInput captureOrigin={captureOrigin} restoreOrigin={restoreOrigin} />);

    fireEvent.keyDown(screen.getByLabelText('Search'), { key: 'Escape' });

    expect(useView.getState().view).toEqual({ kind: 'inbox' });
  });

  it('Escape with an origin restores the mailbox it was entered from', () => {
    render(<SearchInput captureOrigin={captureOrigin} restoreOrigin={restoreOrigin} />);
    const input = screen.getByLabelText('Search');

    fireEvent.change(input, { target: { value: 'invoice' } });
    act(() => {
      vi.advanceTimersByTime(60);
    });
    expect(useView.getState().view).toEqual({ kind: 'search', q: 'invoice' });

    fireEvent.keyDown(input, { key: 'Escape' });

    expect(useView.getState().view).toEqual({ kind: 'inbox' });
    expect((screen.getByLabelText('Search') as HTMLInputElement).value).toBe('');
  });

  it('forgets the search when the field is not on screen', () => {
    const { unmount } = render(<SearchInput captureOrigin={captureOrigin} restoreOrigin={restoreOrigin} />);
    fireEvent.change(screen.getByLabelText('Search'), { target: { value: 'invoice' } });
    act(() => {
      vi.advanceTimersByTime(60);
    });
    unmount();
    useView.getState().setView({ kind: 'inbox' });
    expect(useSearch.getState()).toMatchObject({ query: '', origin: null });
  });

  it('asks no AI about the mail of another account until Enter is pressed again', () => {
    render(<SearchInput captureOrigin={captureOrigin} restoreOrigin={restoreOrigin} />);
    act(() => {
      startAnswer('when is the boat trip?');
    });
    expect(useSearch.getState().scope).toBe('answer');
    act(() => {
      useView.getState().setScope('second');
    });
    act(() => {
      vi.advanceTimersByTime(60);
    });
    expect(useSearch.getState()).toMatchObject({ query: 'when is the boat trip?', scope: 'local' });
  });
});
