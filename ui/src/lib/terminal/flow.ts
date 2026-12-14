// Batches "bytes rendered" acknowledgements back to Rust, which pauses output when the
// renderer falls more than ~1 MB behind (see crates/session/src/flow.rs).

const ACK_THRESHOLD = 64 * 1024;
const ACK_DELAY_MS = 16;

export class AckBatcher {
  private pending = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private id: string | null = null;

  constructor(private readonly send: (id: string, bytes: number) => void) {}

  /** Output can arrive before the open call returns the id; acks wait for it. */
  setId(id: string) {
    this.id = id;
    this.flush();
  }

  ack(bytes: number) {
    this.pending += bytes;
    if (this.pending >= ACK_THRESHOLD) this.flush();
    else if (this.timer === undefined) this.timer = setTimeout(() => this.flush(), ACK_DELAY_MS);
  }

  flush() {
    clearTimeout(this.timer);
    this.timer = undefined;
    if (this.id === null || this.pending === 0) return;
    const bytes = this.pending;
    this.pending = 0;
    this.send(this.id, bytes);
  }

  dispose() {
    clearTimeout(this.timer);
  }
}
