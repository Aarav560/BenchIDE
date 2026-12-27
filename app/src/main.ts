import '@fontsource-variable/inter/wght.css';
import '@fontsource-variable/geist-mono/wght.css';
import './look.css';
import { mount } from 'svelte';

// A view in a window of its own needs neither the editor nor the ports.
const ui = location.search.includes('view=') ? import('./ui/Popout.svelte') : import('./ui/Window.svelte');
void ui.then(({ default: Page }) => mount(Page, { target: document.getElementById('app')! }));
