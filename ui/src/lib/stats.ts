// Phase 0 measurements. Plain (non-reactive) counters: updated on every output chunk, read
// by the HUD a few times per second, so hot paths never trigger Svelte re-renders.

const LATENCY_SAMPLES = 50;
const BENCH_MARKER = '__BENCH_42__';
const MARKER_FIRST_BYTE = BENCH_MARKER.charCodeAt(0);
export const BENCH_BYTES = 100 * 1024 * 1024;
/** `$((40+2))` keeps the marker out of the echoed command line itself. */
export const BENCH_COMMAND =
  `yes "$(printf '%079d' 0)" | head -c ${BENCH_BYTES}; echo __BENCH_$((40+2))__\r`;

export interface BenchResult {
  mb: number;
  seconds: number;
  mbPerSec: number;
  chunks: number;
  maxGapMs: number;
}

class Stats {
  renderer = 'unknown';
  totalBytes = 0;
  /** Bytes received since the last `sample()`. */
  private windowBytes = 0;
  private windowStart = performance.now();

  private inputAt: number | null = null;
  private latencies: number[] = [];

  private bench: { start: number; bytes: number; chunks: number; lastChunk: number; maxGap: number } | null = null;
  private benchTail = '';
  lastBench: BenchResult | null = null;
  onBenchDone: ((r: BenchResult) => void) | null = null;

  get benchRunning() {
    return this.bench !== null;
  }

  markInput() {
    if (this.inputAt === null && !this.bench) this.inputAt = performance.now();
  }

  onOutput(data: Uint8Array) {
    const now = performance.now();
    this.totalBytes += data.length;
    this.windowBytes += data.length;

    if (this.inputAt !== null) {
      this.latencies.push(now - this.inputAt);
      if (this.latencies.length > LATENCY_SAMPLES) this.latencies.shift();
      this.inputAt = null;
    }

    const b = this.bench;
    if (b) {
      b.bytes += data.length;
      b.chunks += 1;
      b.maxGap = Math.max(b.maxGap, now - b.lastChunk);
      b.lastChunk = now;
      if (this.findMarker(data)) this.finishBench(now);
    }
  }

  /**
   * Looks for the end marker anywhere in the chunk (the shell prompt is often redrawn right
   * after it, so it isn't necessarily at the end) and across chunk boundaries. The payload is
   * all '0'/CR/LF, so the native `indexOf('_')` skips it at memcpy-like speed.
   */
  private findMarker(data: Uint8Array): boolean {
    const n = BENCH_MARKER.length;
    const head = String.fromCharCode(...data.subarray(0, n));
    if ((this.benchTail + head).includes(BENCH_MARKER)) return true;
    for (let i = data.indexOf(MARKER_FIRST_BYTE); i !== -1; i = data.indexOf(MARKER_FIRST_BYTE, i + 1)) {
      if (i + n > data.length) break;
      if (String.fromCharCode(...data.subarray(i, i + n)) === BENCH_MARKER) return true;
    }
    this.benchTail = String.fromCharCode(...data.subarray(Math.max(0, data.length - (n - 1))));
    return false;
  }

  private benchSeq = 0;

  /** Returns an id for this run, for use with `abortBench`. */
  startBench(): number {
    const now = performance.now();
    this.bench = { start: now, bytes: 0, chunks: 0, lastChunk: now, maxGap: 0 };
    this.benchTail = '';
    return ++this.benchSeq;
  }

  /** Gives up on a benchmark whose end marker never arrived. Returns true if one was running. */
  abortBench(run: number): boolean {
    if (run !== this.benchSeq || this.bench === null) return false;
    this.bench = null;
    return true;
  }

  private finishBench(now: number) {
    const b = this.bench!;
    this.bench = null;
    const seconds = (now - b.start) / 1000;
    const mb = b.bytes / 1e6;
    this.lastBench = { mb, seconds, mbPerSec: mb / seconds, chunks: b.chunks, maxGapMs: b.maxGap };
    this.onBenchDone?.(this.lastBench);
  }

  /** Throughput since the previous call, plus echo latency stats. */
  sample() {
    const now = performance.now();
    const secs = (now - this.windowStart) / 1000;
    const mbPerSec = secs > 0 ? this.windowBytes / 1e6 / secs : 0;
    this.windowBytes = 0;
    this.windowStart = now;
    const sorted = [...this.latencies].sort((a, b) => a - b);
    const p = (q: number) => (sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] : null);
    return { mbPerSec, latencyP50: p(0.5), latencyP95: p(0.95), samples: sorted.length };
  }
}

export const stats = new Stats();
