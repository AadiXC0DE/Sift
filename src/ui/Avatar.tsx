import type React from 'react';
import { avatarHue, initials } from '../lib/names';

export function Avatar({
  email,
  name,
  size = 28,
  image,
  color,
}: {
  email: string;
  name?: string | null;
  size?: number;
  image?: string | null;
  /** The person's own colour, for the user's accounts. Otherwise it follows the address. */
  color?: string;
}) {
  const hue = avatarHue(email);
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
  return (
    <div
      className="sift-avatar"
      style={
        {
          width: size,
          height: size,
          fontSize: Math.round(size * 0.38),
          '--tone': color ?? `oklch(0.55 0.12 ${hue})`,
        } as React.CSSProperties
      }
    >
      {initials(email, name)}
    </div>
  );
}
