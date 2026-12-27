export const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

/** One switch for all motion: the system setting, or the user's own. */
export const motion = { reduced: matchMedia('(prefers-reduced-motion: reduce)').matches };

/** Can be sent somewhere else at any moment and keeps its speed. */
export class Spring {
  x: number;
  target: number;
  private v = 0;
  private running = false;

  constructor(x: number, private apply: (x: number) => void, private k = 260, private c = 32) {
    this.x = this.target = x;
    apply(x);
  }

  set(x: number) {
    this.x = this.target = x;
    this.v = 0;
    this.apply(x);
  }

  to(target: number) {
    this.target = target;
    if (motion.reduced) return this.set(target);
    if (this.running) return;
    this.running = true;
    let last = performance.now();
    const step = (now: number) => {
      this.advance(clamp((now - last) / 1000, 0, 0.05));
      last = now;
      this.apply(this.x);
      if (this.running) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  /** Small fixed steps, so the motion is the same at 60 and 144 Hz. */
  private advance(dt: number) {
    for (; dt > 1e-6; dt -= 1 / 240) {
      const h = Math.min(dt, 1 / 240);
      this.v += (-this.k * (this.x - this.target) - this.c * this.v) * h;
      this.x += this.v * h;
    }
    const near = 1 + Math.abs(this.target);
    if (Math.abs(this.x - this.target) < 0.0005 * near && Math.abs(this.v) < 0.01 * near) {
      this.x = this.target;
      this.v = 0;
      this.running = false;
    }
  }
}
