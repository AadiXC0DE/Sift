import { act, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { isFrom, useFaces } from '../features/faces/store';
import { useAccounts } from '../stores/accountsStore';
import { Avatar } from './Avatar';

const shop = { domain: 'shop.example', look: 'any', png: 'AAAA' };
const known = () => useFaces.setState({ known: {}, loaded: true });

beforeEach(known);
afterEach(() => vi.useRealTimers());

describe('Avatar', () => {
  it('shows a logo only where the backend allows one', () => {
    useFaces.getState().change({ found: [shop], gone: [] });
    const allowed = render(<Avatar email="news@mail.shop.example" name="Shop" face="shop.example" />);
    expect(allowed.container.querySelector('img')?.src).toContain('base64,AAAA');
    // A first message, or one that nobody could confirm.
    const not = render(<Avatar email="news@shop.example" name="Shop" />);
    expect(not.container.querySelector('img')).toBeNull();
    expect(not.container.textContent).toBe('S');
  });

  it('gives the logo to nobody else in the conversation', () => {
    useFaces.getState().change({ found: [shop], gone: [] });
    const { container } = render(<Avatar email="ann@post.example" name="Ann Lee" face="shop.example" />);
    expect(container.querySelector('img')).toBeNull();
    expect(container.textContent).toBe('AL');
    expect(isFrom('a@notshop.example', 'shop.example')).toBe(false);
    expect(isFrom('a@SHOP.example', 'shop.example')).toBe(true);
  });

  it('shows no initials that would be replaced a moment later', () => {
    useFaces.setState({ known: {}, loaded: false });
    const { container } = render(<Avatar email="news@shop.example" name="Shop" face="shop.example" />);
    expect(container.textContent).toBe('');
    act(() => useFaces.setState({ loaded: true }));
    expect(container.textContent).toBe('S');
  });

  it('lays a new logo over the initials, and then takes them away', () => {
    vi.useFakeTimers();
    const { container } = render(<Avatar email="news@shop.example" name="Shop" face="shop.example" />);
    act(() => useFaces.getState().change({ found: [shop], gone: [] }));
    expect(container.querySelector('.sift-avatar .sift-face')).not.toBeNull();
    act(() => void vi.runAllTimers());
    expect(container.querySelector('.sift-avatar')).toBeNull();
    expect(container.querySelector('.sift-face')).not.toBeNull();
    act(() => useFaces.getState().change({ found: [], gone: ['shop.example'] }));
    expect(container.textContent).toBe('S');
  });

  it('gives the user the colour of their account', () => {
    const tone = (el: HTMLElement) =>
      el.querySelector<HTMLElement>('.sift-avatar')!.style.getPropertyValue('--tone');
    const before = render(<Avatar email="Me@post.example" />);
    const other = tone(before.container);
    act(() => useAccounts.setState({ accounts: [{ email: 'me@post.example', color: 'green' }] as never }));
    expect(tone(before.container)).not.toBe(other);
    act(() => useAccounts.setState({ accounts: [] }));
  });
});
