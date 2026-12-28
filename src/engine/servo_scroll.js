// Keep a BFCache entry's offsets in its own document, never in site storage.
(() => {
  if (window !== top) return;
  let position;
  addEventListener('pagehide', () => {
    position = [scrollX, scrollY, location.href];
  });
  addEventListener('pageshow', event => {
    const saved = position;
    position = null;
    if (!event.persisted || !saved || history.scrollRestoration === 'manual') return;
    requestAnimationFrame(() => {
      if (saved[2] === location.href && !scrollX && !scrollY && history.scrollRestoration !== 'manual') {
        scrollTo(saved[0], saved[1]);
      }
    });
  });
})();
