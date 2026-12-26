import { afterEach, describe, it, expect, vi, beforeEach } from 'vitest';
import { setPlatform } from '../lib/platform';
import { combo, KeymapEngine, type Binding, type Scope } from './engine';
import { defaultBindings } from './defaults';

function key(k: string, opts: Partial<KeyboardEventInit> = {}): KeyboardEvent {
  return new KeyboardEvent('keydown', { key: k, bubbles: true, ...opts });
}

describe('P1-T07 sequences and input guard', () => {
  let e: KeymapEngine;
  beforeEach(() => {
    e = new KeymapEngine();
    e.register(defaultBindings);
  });
  it('g then i within 800ms fires goInbox', () => {
    const fn = vi.fn();
    e.onAction = fn;
    e.handle(key('g'), ['global']);
    e.handle(key('i'), ['global']);
    expect(fn).toHaveBeenCalledWith('goInbox', 'g i');
  });
  it('after 900ms it does not fire (simulated by manual clear)', () => {
    const fn = vi.fn();
    e.onAction = fn;
    e.handle(key('g'), ['global']);
    e.clearSeq();
    e.handle(key('i'), ['global']);
    expect(fn).not.toHaveBeenCalledWith('goInbox', expect.anything());
  });
  it('typing in input does not fire e', () => {
    const fn = vi.fn();
    e.onAction = fn;
    const input = document.createElement('input');
    document.body.appendChild(input);
    const ev = key('e');
    Object.defineProperty(ev, 'target', { value: input });
    e.handle(ev, ['list']);
    expect(fn).not.toHaveBeenCalled();
    input.remove();
  });
});

describe('Enter on a button', () => {
  const press = (eng: KeymapEngine, target: HTMLElement) => {
    const ev = key('Enter');
    Object.defineProperty(ev, 'target', { value: target });
    return eng.handle(ev, ['list']);
  };
  it('presses it after Tab, and opens the conversation after a click', () => {
    const eng = new KeymapEngine();
    eng.register([{ key: '↩', scope: 'list', action: 'open' }]);
    const open = vi.fn(() => true);
    eng.subscribe(open);
    const button = document.createElement('button');
    expect(press(eng, button)).toBe(true);
    eng.handle(key('Tab'), ['list']);
    expect(press(eng, button)).toBe(false);
    expect(press(eng, document.body)).toBe(true);
    expect(open).toHaveBeenCalledTimes(2);
  });
});

describe('P1-T08 scope precedence', () => {
  it('thread binding for o beats list when thread active', () => {
    const eng = new KeymapEngine();
    eng.register([
      { key: 'o', scope: 'list', action: 'open' },
      { key: 'o', scope: 'thread', action: 'toggleMsg' },
    ]);
    expect(eng.lookup('o', ['list', 'thread'])?.action).toBe('toggleMsg');
    expect(eng.lookup('o', ['list'])?.action).toBe('open');
  });
});

describe('P3.5 scoped action routing', () => {
  let e: KeymapEngine;
  beforeEach(() => {
    e = new KeymapEngine();
    e.register(defaultBindings);
  });

  it('never claims a key while an IME is composing', () => {
    const fn = vi.fn();
    e.subscribe(({ action }) => {
      fn(action);
      return true;
    });
    const ev = key('j', { isComposing: true } as Partial<KeyboardEventInit>);
    expect(e.handle(ev, ['global', 'list'])).toBe(false);
    expect(fn).not.toHaveBeenCalled();
  });

  it('dispatches to the innermost scope that owns the binding', () => {
    const seen: string[] = [];
    e.subscribe(({ action, scope }) => {
      seen.push(`${scope}:${action}`);
      return true;
    });
    e.handle(key('o'), ['global', 'list', 'thread']);
    e.handle(key('j'), ['global', 'list', 'thread']);
    expect(seen).toEqual(['thread:toggleMsg', 'list:focusNext']);
  });

  it('only the subscriber for the resolved scope runs', () => {
    const listHandler = vi.fn(() => true);
    const threadHandler = vi.fn(() => true);
    e.subscribe(({ scope }) => (scope === 'list' ? listHandler() : false));
    e.subscribe(({ scope }) => (scope === 'thread' ? threadHandler() : false));
    e.handle(key('e'), ['global', 'list', 'thread']);
    expect(threadHandler).toHaveBeenCalledTimes(1);
    expect(listHandler).not.toHaveBeenCalled();
    e.handle(key('e'), ['global', 'list']);
    expect(listHandler).toHaveBeenCalledTimes(1);
  });
});

describe('fall-through and symbols', () => {
  const run = (bindings: Binding[], ev: KeyboardEvent, active: Scope[], owned: Scope[]) => {
    const e = new KeymapEngine();
    e.register(bindings);
    const seen: string[] = [];
    e.subscribe(({ action, scope }) => {
      if (!owned.includes(scope)) return false;
      seen.push(`${scope}:${action}`);
      return true;
    });
    const claimed = e.handle(ev, active);
    return { seen, claimed };
  };

  it('reaches the reader when the list is not mounted', () => {
    const { seen } = run(defaultBindings, key('e'), ['global', 'thread', 'list'], ['thread']);
    expect(seen).toEqual(['thread:archive']);
  });

  it('leaves an unclaimed key to the browser', () => {
    expect(run(defaultBindings, key('e'), ['global', 'list'], []).claimed).toBe(false);
  });

  it.each([
    ['#', 'trash'],
    ['!', 'spam'],
  ])('matches %s even though typing it needs Shift', (symbol, action) => {
    const { seen } = run(defaultBindings, key(symbol, { shiftKey: true }), ['global', 'list'], ['list']);
    expect(seen).toEqual([`list:${action}`]);
  });

  it('keeps Shift for letters', () => {
    expect(combo(key('U', { shiftKey: true }))).toBe('⇧u');
    expect(combo(key('ArrowDown', { shiftKey: true }))).toBe('⇧↓');
  });

  it('does not lose a sequence to a modifier key', () => {
    const e = new KeymapEngine();
    e.register(defaultBindings);
    const fn = vi.fn();
    e.onAction = fn;
    e.handle(key('g'), ['global']);
    e.handle(key('Shift', { shiftKey: true }), ['global']);
    e.handle(key('i'), ['global']);
    expect(fn).toHaveBeenCalledWith('goInbox', 'g i');
  });
});

describe('primary modifier per platform', () => {
  afterEach(() => setPlatform('macos'));

  it('is Command on macOS and Ctrl elsewhere', () => {
    expect(combo(key('k', { metaKey: true }))).toBe('⌘k');
    expect(combo(key('k', { ctrlKey: true }))).toBe('⌃k');
    setPlatform('windows');
    expect(combo(key('k', { ctrlKey: true }))).toBe('⌘k');
    expect(combo(key('k', { metaKey: true }))).toBe('k');
  });

  it('treats AltGr as typing, not as a chord', () => {
    setPlatform('windows');
    const ev = key('#', { ctrlKey: true, altKey: true });
    Object.defineProperty(ev, 'getModifierState', { value: (m: string) => m === 'AltGraph' });
    expect(combo(ev)).toBe('#');
  });
});
