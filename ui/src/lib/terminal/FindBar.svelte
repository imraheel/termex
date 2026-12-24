<script lang="ts" module>
  export interface FindOptions {
    caseSensitive: boolean;
    wholeWord: boolean;
    regex: boolean;
  }

  const OPTIONS_KEY = 'termex.find-options';

  function loadOptions(): FindOptions {
    const fallback = { caseSensitive: false, wholeWord: false, regex: false };
    try {
      const v = JSON.parse(localStorage.getItem(OPTIONS_KEY) ?? '{}');
      return {
        caseSensitive: v.caseSensitive === true,
        wholeWord: v.wholeWord === true,
        regex: v.regex === true,
      };
    } catch {
      return fallback;
    }
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import type { ISearchOptions, SearchAddon } from '@xterm/addon-search';
  import ArrowUp from '@lucide/svelte/icons/arrow-up';
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import CaseSensitive from '@lucide/svelte/icons/case-sensitive';
  import WholeWord from '@lucide/svelte/icons/whole-word';
  import Regex from '@lucide/svelte/icons/regex';
  import X from '@lucide/svelte/icons/x';

  interface Props {
    search: SearchAddon;
    onclose: () => void;
  }
  let { search, onclose }: Props = $props();

  /** The addon stops counting here (its default highlight limit). */
  const LIMIT = 1000;
  // Hex only: xterm's decorations don't take rgba() or other color functions.
  const DECORATIONS: ISearchOptions['decorations'] = {
    matchBackground: '#5c5c66',
    matchOverviewRuler: '#9696a0',
    activeMatchBackground: '#b8860b',
    activeMatchBorder: '#ffd75f',
    activeMatchColorOverviewRuler: '#ffd75f',
  };

  let input: HTMLInputElement;
  let query = $state('');
  let options = $state(loadOptions());
  let count = $state(0);
  let index = $state(-1);
  let invalid = $state(false);

  /** ⌘F again while the bar is open: select the text, ready to type over. */
  export function focusInput() {
    input?.focus();
    input?.select();
  }

  function reset() {
    search.clearDecorations();
    count = 0;
    index = -1;
  }

  /** Up finds older output (the newest is at the bottom), like Tabby and iTerm. */
  function find(direction: 'up' | 'down', incremental = false) {
    if (!query) return reset();
    const opts: ISearchOptions = { ...options, incremental, decorations: DECORATIONS };
    try {
      if (direction === 'up') search.findPrevious(query, opts);
      else search.findNext(query, opts);
      invalid = false;
    } catch {
      // An unfinished regular expression, e.g. `foo(`.
      invalid = true;
      reset();
    }
  }

  // Search as you type, and again when an option changes.
  $effect(() => {
    const { caseSensitive, wholeWord, regex } = options;
    localStorage.setItem(OPTIONS_KEY, JSON.stringify({ caseSensitive, wholeWord, regex }));
    if (!query) {
      invalid = false;
      reset();
      return;
    }
    const timer = setTimeout(() => find('up', true), 120);
    return () => clearTimeout(timer);
  });

  onMount(() => {
    const sub = search.onDidChangeResults((r) => {
      count = r.resultCount;
      index = r.resultIndex;
    });
    focusInput();
    return () => {
      sub.dispose();
      search.clearDecorations();
    };
  });

  const status = $derived(
    !query
      ? ''
      : invalid
        ? 'Invalid'
        : count === 0
          ? 'No results'
          : `${index >= 0 ? index + 1 : '–'} of ${count >= LIMIT ? `${LIMIT}+` : count}`,
  );

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      find(e.shiftKey ? 'down' : 'up');
    } else if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
    }
  }
</script>

<div class="find" role="search">
  <input
    bind:this={input}
    bind:value={query}
    onkeydown={keydown}
    class:none={!!query && (invalid || count === 0)}
    placeholder="Find"
    aria-label="Find in terminal"
    spellcheck="false"
    autocapitalize="off"
    autocomplete="off"
  />
  <span class="count" aria-live="polite">{status}</span>
  <button title="Search up (Enter)" disabled={!count} onclick={() => find('up')}>
    <ArrowUp size={15} aria-hidden="true" />
  </button>
  <button title="Search down (Shift+Enter)" disabled={!count} onclick={() => find('down')}>
    <ArrowDown size={15} aria-hidden="true" />
  </button>
  <span class="sep"></span>
  <button
    class:on={options.caseSensitive}
    aria-pressed={options.caseSensitive}
    title="Match case"
    onclick={() => (options.caseSensitive = !options.caseSensitive)}
  >
    <CaseSensitive size={16} aria-hidden="true" />
  </button>
  <button
    class:on={options.wholeWord}
    aria-pressed={options.wholeWord}
    title="Whole word"
    onclick={() => (options.wholeWord = !options.wholeWord)}
  >
    <WholeWord size={16} aria-hidden="true" />
  </button>
  <button
    class:on={options.regex}
    aria-pressed={options.regex}
    title="Regular expression"
    onclick={() => (options.regex = !options.regex)}
  >
    <Regex size={15} aria-hidden="true" />
  </button>
  <span class="sep"></span>
  <button title="Close (Esc)" onclick={onclose}>
    <X size={15} strokeWidth={2} aria-hidden="true" />
  </button>
</div>

<style>
  .find {
    position: absolute;
    top: 6px;
    right: 18px;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px;
    max-width: calc(100% - 36px);
    box-sizing: border-box;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
  }
  input {
    width: 190px;
    min-width: 60px;
    flex: 0 1 auto;
    height: 26px;
    padding: 0 8px;
    font-size: 12.5px;
  }
  input.none {
    border-color: var(--danger);
  }
  .count {
    min-width: 64px;
    padding: 0 6px;
    font-size: 11.5px;
    color: var(--fg-muted);
    text-align: right;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    padding: 0;
    color: var(--fg-muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
  }
  button:hover:not(:disabled) {
    color: var(--fg);
    background: var(--bg-hover);
  }
  button:disabled {
    opacity: 0.4;
  }
  button.on {
    color: var(--accent);
    background: rgba(var(--accent-rgb), 0.15);
    border-color: rgba(var(--accent-rgb), 0.5);
  }
  .sep {
    width: 1px;
    height: 16px;
    margin: 0 3px;
    background: var(--border);
  }
</style>
