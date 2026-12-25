import React, { useState, type ComponentType } from 'react';

/**
 * A part of the app in its own chunk that shows at once when the chunk is
 * already here. `React.lazy` always suspends the first time, and React then
 * holds the result back for 300 ms: long enough to lose the first word
 * somebody types into it.
 */
export function lazyNow<P extends object>(
  load: () => Promise<ComponentType<P>>,
): ComponentType<P> & { preload: () => void } {
  let loaded: ComponentType<P> | null = null;
  const fetchPart = async () => {
    loaded = await load();
    return { default: loaded };
  };
  const Lazy = React.lazy(fetchPart) as unknown as ComponentType<P>;
  function Part(props: P) {
    // Chosen once: switching later would throw away what was typed.
    const [Chosen] = useState(() => loaded ?? Lazy);
    return <Chosen {...props} />;
  }
  return Object.assign(Part, { preload: () => void fetchPart().catch(() => {}) });
}
