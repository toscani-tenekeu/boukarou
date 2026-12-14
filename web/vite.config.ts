import { fileURLToPath, URL } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';

export default defineConfig({
  plugins: [solid(), tailwindcss()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  // The API (and the console's WebSocket under /api/instances/:id/terminal) runs on :1974.
  server: { proxy: { '/api': { target: 'http://127.0.0.1:1974', ws: true } } },
});
