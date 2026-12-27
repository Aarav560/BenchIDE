import '@fontsource-variable/inter/wght.css';
import '@fontsource-variable/geist-mono/wght.css';
import './look.css';
import { mount } from 'svelte';
import Window from './ui/Window.svelte';

mount(Window, { target: document.getElementById('app')! });
