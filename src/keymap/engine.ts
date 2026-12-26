import { useEffect, useRef } from 'react';
import { isMac } from '../lib/platform';

export type Scope = 'global' | 'list' | 'thread';
export interface Binding {
  key: string;
  scope: Scope;
  action: string;
}

export interface ResolvedAction {
  action: string;
  raw: string;
  scope: Scope;
}

/** Returns true when the handler owned the action (and stops the fan-out). */
export type ActionHandler = (resolved: ResolvedAction) => boolean;

const EDITING_CHORDS = new Set(['⌘a', '⌘c', '⌘v', '⌘x', '⌘y', '⌘z', '⌘⇧z']);

export class KeymapEngine {
  bindings = new Map<string, Binding[]>();
  seq: string | null = null;
  seqTimer: ReturnType<typeof setTimeout> | undefined = undefined;
  onAction: (action: string, raw: string) => void = () => {};
  pendingHint: (s: string | null) => void = () => {};
  private handlers: ActionHandler[] = [];
  /** The focus was put where it is with Tab, not left there by a click. */
  byTab = false;

  /** Feature scopes subscribe by scope; the engine already resolved precedence. */
  subscribe(handler: ActionHandler): () => void {
    this.handlers.push(handler);
    return () => {
      const i = this.handlers.indexOf(handler);
      if (i >= 0) this.handlers.splice(i, 1);
    };
  }

  /**
   * Offer a key to each active scope, innermost first, until one owns it. A
   * scope can be active while its feature is unmounted (the list, when the
   * reader is full width), so an unclaimed binding falls through instead of
   * swallowing the key.
   */
  private dispatch(key: string, active: Scope[]): boolean {
    const scopes = this.scopesFor(active);
    if (!scopes.includes('global')) scopes.push('global');
    for (const scope of scopes) {
      const hit = this.bindings.get(`${scope}:${key}`)?.[0];
      if (!hit) continue;
      for (const handler of [...this.handlers]) {
        if (handler({ action: hit.action, raw: key, scope })) return true;
      }
      if (scope === 'global') {
        this.onAction(hit.action, key);
        return true;
      }
    }
    return false;
  }

  register(bindings: Binding[]) {
    this.bindings.clear();
    for (const b of bindings) {
      const k = `${b.scope}:${b.key}`;
      if (!this.bindings.has(k)) this.bindings.set(k, []);
      this.bindings.get(k)!.push(b);
    }
  }

  scopesFor(active: Scope[]): Scope[] {
    // innermost last; lookup innermost outward
    return [...active].reverse();
  }

  handle(e: KeyboardEvent, active: Scope[]): boolean {
    const t = e.target as HTMLElement | null;
    const typing = !!t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
    if (e.key === 'Tab') this.byTab = true;
    if (e.key === 'Escape') {
      this.clearSeq();
      return false; // let Esc handlers run
    }
    // Never claim a key while an IME is composing; the candidate window owns it.
    if (e.isComposing || e.keyCode === 229) return false;
    if (typing) {
      // App chords such as ⌘K work from any field; the editing ones are its own.
      const chord = combo(e);
      if (!chord.startsWith('⌘') || EDITING_CHORDS.has(chord)) return false;
      if (!this.dispatch(chord, ['global'])) return false;
      e.preventDefault();
      return true;
    }
    // A modifier on its own is not a key; it must not cancel a pending sequence.
    if (['Shift', 'Control', 'Alt', 'Meta', 'AltGraph'].includes(e.key)) return false;
    const key = combo(e);
    // Somebody who went to a button with Tab means that button. After a click
    // the focus stays on it too, but then Enter is for the list again.
    if (
      this.byTab &&
      !this.seq &&
      (key === '↩' || key === 'space') &&
      t?.closest?.('button, a[href], summary, [role=button]')
    ) {
      return false;
    }
    // sequences: 'g' then 'i'
    if (this.seq) {
      const full = `${this.seq} ${key}`;
      this.clearSeq();
      if (!this.dispatch(full, active)) return false;
      e.preventDefault();
      return true;
    }
    // check if key is a sequence starter (any binding starts with "key ")
    if (this.isPrefix(key)) {
      e.preventDefault();
      this.seq = key;
      this.pendingHint(key);
      clearTimeout(this.seqTimer);
      this.seqTimer = setTimeout(() => this.clearSeq(), 800);
      return true;
    }
    if (!this.dispatch(key, active)) return false;
    e.preventDefault();
    return true;
  }

  lookup(key: string, active: Scope[]): Binding | undefined {
    for (const s of this.scopesFor(active)) {
      const arr = this.bindings.get(`${s}:${key}`);
      if (arr?.length) return arr[0];
    }
    // global fallback already in active if included; ensure global checked
    if (!active.includes('global')) {
      const arr = this.bindings.get(`global:${key}`);
      if (arr?.length) return arr[0];
    }
    return undefined;
  }

  isPrefix(key: string): boolean {
    for (const k of this.bindings.keys()) {
      const bare = k.split(':')[1];
      if (bare.startsWith(`${key} `)) return true;
    }
    return false;
  }

  clearSeq() {
    this.seq = null;
    clearTimeout(this.seqTimer);
    this.seqTimer = undefined;
    this.pendingHint(null);
  }
}

/**
 * One keydown in the binding notation. `⌘` is the primary modifier: Command on
 * macOS, Ctrl elsewhere.
 */
export function combo(e: KeyboardEvent): string {
  let k = e.key;
  if (k === ' ') k = 'space';
  else if (k === 'ArrowDown') k = '↓';
  else if (k === 'ArrowUp') k = '↑';
  else if (k === 'Enter') k = '↩';
  else if (k === 'Backspace') k = '⌫';
  else if (k === 'Delete') k = 'del';
  // Shift is part of how a symbol is typed (`#`, `!` and `?` need it on most
  // layouts), so it is only a modifier for letters and named keys.
  const shiftIsModifier = k.length > 1 || k.toLowerCase() !== k.toUpperCase() || /[↓↑↩⌫]/.test(k);
  if (k.length === 1) k = k.toLowerCase();
  const mac = isMac();
  // AltGr reports Ctrl+Alt on Windows; it types a character, it is not a chord.
  const altGr = !mac && e.getModifierState?.('AltGraph');
  let mods = '';
  if (mac ? e.metaKey : e.ctrlKey && !altGr) mods += '⌘';
  if (mac && e.ctrlKey) mods += '⌃';
  if (e.altKey && !altGr) mods += '⌥';
  if (e.shiftKey && shiftIsModifier) mods += '⇧';
  return mods + k;
}

export const engine = new KeymapEngine();
if (typeof window !== 'undefined') window.addEventListener('pointerdown', () => (engine.byTab = false), true);

/**
 * Register handlers for the actions the engine resolved in `scope`. The engine
 * is the single keydown owner (see `App`); features only receive action names,
 * so remapping a binding never requires touching feature key handlers.
 */
export function useKeymap(scope: Scope, map: Record<string, () => void>) {
  const mapRef = useRef(map);
  mapRef.current = map;
  useEffect(
    () =>
      engine.subscribe(({ action, scope: resolved }) => {
        if (resolved !== scope) return false;
        const run = mapRef.current[action];
        if (!run) return false;
        run();
        return true;
      }),
    [scope],
  );
}
