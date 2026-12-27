import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  // Monaco alone is larger than the default warning limit, and it loads from disk.
  build: { target: 'es2022', chunkSizeWarningLimit: 6000 },
});
