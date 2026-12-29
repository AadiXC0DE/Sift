import type React from 'react';
import '../styles/panels.css';
import { Avatar } from './Avatar';
import { EmptyState } from './EmptyState';

/** Nothing in this view, and the one thing to do about it. */
export function NothingHere({
  children,
  ...what
}: React.ComponentProps<typeof EmptyState> & { children?: React.ReactNode }) {
  return (
    <div className="sift-panel-none">
      <EmptyState {...what} />
      {children}
    </div>
  );
}

/**
 * Somebody of whom only a name, or only an address, is known here. A name has
 * no color of its own: that comes from the address, and must not be another.
 */
export function NamedFace({ who, size = 28 }: { who: string; size?: number }) {
  const address = who.includes('@');
  return (
    <span className="sift-panel-face" data-named={!address || undefined}>
      <Avatar email={address ? who : ''} name={address ? null : who} size={size} />
    </span>
  );
}
