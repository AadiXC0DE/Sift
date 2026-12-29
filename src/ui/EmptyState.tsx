import type React from 'react';

export function EmptyState({ icon, line, sub }: { icon?: React.ReactNode; line: string; sub?: string }) {
  return (
    <div className="sift-empty">
      {icon && <div>{icon}</div>}
      <p>{line}</p>
      {sub && <small>{sub}</small>}
    </div>
  );
}
