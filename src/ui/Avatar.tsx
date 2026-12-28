import type React from 'react';
import { ownerOf } from '../features/addresses/senders';
import { isFrom, useFaces, type Logo } from '../features/faces/store';
import { accentHex } from '../lib/colors';
import { avatarHue, initials } from '../lib/names';
import { useAccounts } from '../stores/accountsStore';

/**
 * Who something is from: a person's initials in a circle, or an organization's
 * logo in a square. It always stands beside the name, so it is not read out.
 */
export function Avatar({
  email,
  name,
  size = 28,
  image,
  face,
}: {
  email: string;
  name?: string | null;
  size?: number;
  image?: string | null;
  /** The organization whose logo may be shown here, as the backend says. */
  face?: string | null;
}) {
  const theirs = face && isFrom(email, face) ? face : null;
  const logo = useFaces((s) => (theirs ? s.known[theirs] : undefined));
  const waiting = useFaces((s) => theirs !== null && !s.loaded);
  // One person has one colour everywhere, and the user's own is their account's.
  const own = useAccounts((s) => ownerOf(s.accounts, email)?.color);
  if (image)
    return (
      <img
        src={image}
        alt=""
        width={size}
        height={size}
        style={{ borderRadius: '50%', width: size, height: size }}
      />
    );
  if (waiting) return <div className="sift-face" aria-hidden style={{ width: size, height: size }} />;
  if (logo && !logo.isNew) return <Face logo={logo} size={size} />;
  const letters = initials(email, name);
  return (
    <div
      className="sift-avatar"
      aria-hidden
      style={
        {
          width: size,
          height: size,
          fontSize: Math.round(size * (letters.length > 1 ? 0.38 : 0.44) * 2) / 2,
          '--tone': own ? accentHex(own) : `oklch(0.55 0.12 ${avatarHue(email)})`,
        } as React.CSSProperties
      }
    >
      {letters}
      {logo && <Face logo={logo} size={size} />}
    </div>
  );
}

function Face({ logo, size }: { logo: Logo; size: number }) {
  return (
    <div
      className="sift-face"
      data-look={logo.look}
      data-new={logo.isNew || undefined}
      aria-hidden
      style={{ width: size, height: size }}
    >
      <img src={logo.src} alt="" width={size} height={size} decoding="sync" draggable={false} />
    </div>
  );
}
