import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  base: './',
  plugins: [svelte()],
  build: {
    target: 'es2022',
  },
  server: { port: 5291, strictPort: true },
  preview: { port: 5291, strictPort: true },
});
