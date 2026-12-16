import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { isMac } from './lib/platform';

// Platform-specific styles (e.g. Windows scrollbars) hang off this class.
document.documentElement.classList.add(isMac ? 'platform-mac' : 'platform-windows');

export default mount(App, { target: document.getElementById('app')! });
