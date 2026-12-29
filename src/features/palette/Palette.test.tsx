import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { Palette } from './Palette';

describe('command palette', () => {
  beforeEach(() => {
    localStorage.clear();
    useUi.setState({ compose: null, settings: false, settingsTab: 'General' });
    useView.setState({ view: { kind: 'inbox' } });
  });
  const open = (q: string) => {
    const onClose = vi.fn();
    render(<Palette onClose={onClose} />);
    fireEvent.change(screen.getByRole('combobox'), { target: { value: q } });
    return onClose;
  };

  it('runs Compose from a click and from Enter alike', () => {
    const onClose = open('compose');
    fireEvent.click(screen.getByRole('option', { name: /^Compose/ }));
    expect(useUi.getState().compose).toEqual({ mode: 'new' });
    expect(onClose).toHaveBeenCalled();
    useUi.setState({ compose: null });
    fireEvent.keyDown(screen.getByRole('combobox'), { key: 'Enter' });
    expect(useUi.getState().compose).toEqual({ mode: 'new' });
  });

  it('opens a settings page by name', () => {
    open('shortcuts');
    fireEvent.click(screen.getByRole('option', { name: 'Settings: Shortcuts' }));
    expect(useUi.getState()).toMatchObject({ settings: true, settingsTab: 'Shortcuts' });
  });

  it('starts with what was used last, once each', () => {
    open('go to sent');
    fireEvent.keyDown(screen.getByRole('combobox'), { key: 'Enter' });
    cleanup();
    open('');
    const options = screen.getAllByRole('option').map((o) => o.textContent);
    expect(screen.getByText('Recent')).toBeTruthy();
    expect(options[0]).toContain('Go to Sent');
    expect(options.filter((o) => o?.includes('Go to Sent'))).toHaveLength(1);
  });

  it('falls back to searching mail', () => {
    open('quarterly zebra');
    fireEvent.click(screen.getByText('Search mail for “quarterly zebra”'));
    expect(useView.getState().view).toEqual({ kind: 'search', q: 'quarterly zebra' });
  });
});
