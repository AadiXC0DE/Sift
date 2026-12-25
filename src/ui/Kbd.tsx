import React from 'react';
import { formatShortcut } from '../keymap/format';

/** A key in the binding notation, printed the way this keyboard labels it. */
export function Kbd({ children }: { children: string }) {
  return <kbd className="sift-kbd">{formatShortcut(children)}</kbd>;
}
