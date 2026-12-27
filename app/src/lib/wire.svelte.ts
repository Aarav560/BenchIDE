import type { Crash } from './backend';
import { Stream } from './stream';

export interface Action { label: string; run: () => void }
export interface Offer { text: string; choices: Action[] }

/** One port: its data and what the views need to know about it. Stays open while other sketches are shown. */
export class Wire {
  stream = new Stream();
  /** Points in time that Hold and rewinding show. Read by the draw loops; not reactive on purpose. */
  hold: number | null = null;
  rewind: number | null = null;

  connected = $state(false);
  baud = $state(0);
  recording = $state(false);
  crash = $state.raw<Crash | null>(null);
  /** A view that suits the data, waiting for the user's yes. */
  offer = $state.raw<Offer | null>(null);
  /** The names of the values, for choosing by hand which is which. */
  fields = $state.raw<string[]>([]);

  suits: 'radar' | 'plot' | null = null;
  wanted = false;
  connecting: Promise<boolean> | null = null;

  constructor(readonly port: string) {}

  reset() {
    this.offer = this.crash = null;
    this.hold = this.rewind = null;
    this.suits = null;
    this.fields = [];
    this.stream.clear();
  }
}
