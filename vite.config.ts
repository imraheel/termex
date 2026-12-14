/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  root: 'ui',
  plugins: [svelte()],
  // Load stylesheets in tests (they're checked for CSS older macOS WebKit lacks).
  test: { css: true },
  // Tauri expects a fixed port and prints its own (Rust) errors.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    watch: { ignored: ['**/src-tauri/**', '**/target/**', '**/crates/**'] },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    // WKWebView on macOS 10.15+.
    target: 'safari15',
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    // Served from disk inside the app, not over a network, so one ~500 KB chunk (mostly
    // xterm.js) is fine.
    chunkSizeWarningLimit: 1024,
  },
});
