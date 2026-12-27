/** Calls `draw` before every repaint until the returned function is called. */
export function frames(draw: (now: number, dt: number) => void): () => void {
  let last = performance.now();
  let id = requestAnimationFrame(function step(now) {
    draw(now, Math.min(60, now - last));
    last = now;
    id = requestAnimationFrame(step);
  });
  return () => cancelAnimationFrame(id);
}
