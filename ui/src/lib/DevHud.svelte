<script lang="ts">
  // Developer HUD (View → Developer HUD, ⌥⌘H): renderer, throughput, echo latency, benchmark.
  import { onMount } from 'svelte';
  import * as ipc from './ipc';
  import { BENCH_COMMAND, stats, type BenchResult } from './stats';
  import { registry } from './terminal/registry';
  import { workspace } from './workspace/workspace.svelte';

  let { autorun = false }: { autorun?: boolean } = $props();

  let renderer = $state('…');
  let mbPerSec = $state(0);
  let latency = $state<{ p50: number | null; p95: number | null; n: number }>({ p50: null, p95: null, n: 0 });
  let benchRunning = $state(false);
  let bench = $state<BenchResult | null>(null);

  onMount(() => {
    const timer = setInterval(() => {
      const s = stats.sample();
      renderer = stats.renderer;
      mbPerSec = s.mbPerSec;
      latency = { p50: s.latencyP50, p95: s.latencyP95, n: s.samples };
      benchRunning = stats.benchRunning;
    }, 250);

    stats.onBenchDone = (r) => {
      bench = r;
      benchRunning = false;
      workspace.refocus();
      if (autorun) void ipc.devBenchReport({ ...r, renderer: stats.renderer, userAgent: navigator.userAgent });
    };

    // Autorun waits for the first shell to be ready, then gives its prompt a moment.
    let autoTimer: ReturnType<typeof setInterval> | undefined;
    if (autorun) {
      autoTimer = setInterval(() => {
        if (registry.get(workspace.focusedPaneId)?.sessionId()) {
          clearInterval(autoTimer);
          setTimeout(runBench, 1500);
        }
      }, 50);
    }
    return () => {
      clearInterval(timer);
      clearInterval(autoTimer);
      stats.onBenchDone = null;
    };
  });

  function runBench() {
    const pane = registry.get(workspace.focusedPaneId);
    if (!pane || stats.benchRunning) return;
    const run = stats.startBench();
    benchRunning = true;
    pane.send(BENCH_COMMAND);
    pane.focus();
    setTimeout(() => {
      if (stats.abortBench(run)) {
        benchRunning = false;
        console.error('benchmark timed out');
        if (autorun) void ipc.devBenchReport({ error: 'timeout after 120 s' });
      }
    }, 120_000);
  }

  const ms = (v: number | null) => (v === null ? '–' : `${v.toFixed(1)} ms`);
</script>

<footer>
  <span title="xterm.js renderer">renderer <b>{renderer}</b></span>
  <span title="Output throughput over the last 250 ms">out <b>{mbPerSec.toFixed(1)} MB/s</b></span>
  <span title="Keystroke → echo, last {latency.n} keystrokes">echo p50 <b>{ms(latency.p50)}</b> p95 <b>{ms(latency.p95)}</b></span>
  {#if bench}
    <span class="result" title="{bench.chunks} chunks, longest gap between chunks {bench.maxGapMs.toFixed(0)} ms">
      bench <b>{bench.mb.toFixed(0)} MB / {bench.seconds.toFixed(2)} s = {bench.mbPerSec.toFixed(0)} MB/s</b>
    </span>
  {/if}
  <span class="spacer"></span>
  <button onclick={runBench} disabled={benchRunning}>{benchRunning ? 'Running…' : 'Bench 100 MB'}</button>
</footer>

<style>
  footer {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 3px 10px;
    background: var(--bg-chrome);
    border-top: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 11px;
    white-space: nowrap;
    user-select: none;
  }
  b {
    color: var(--fg);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .result b {
    color: var(--good);
  }
  .spacer {
    flex: 1;
  }
  button {
    font: inherit;
    color: var(--fg);
    background: var(--bg-hover);
    border: 0;
    border-radius: 4px;
    padding: 1px 8px;
  }
  button:disabled {
    opacity: 0.5;
  }
</style>
