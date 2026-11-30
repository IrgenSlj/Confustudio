import { defineConfig } from 'vite';

export default defineConfig({
  base: './',
  build: { target: 'es2022' },
  // 5173 is commonly claimed by other local projects (and their service workers).
  server: { port: 5291, strictPort: true },
  preview: { port: 5291, strictPort: true },
});
