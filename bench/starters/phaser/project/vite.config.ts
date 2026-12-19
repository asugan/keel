import { defineConfig } from 'vite';

export default defineConfig({
  // Files in assets/ are served from the site root: assets/sprites/x.png is sprites/x.png.
  publicDir: 'assets',
  base: './',
  // Phaser alone is over 1 MB.
  build: { chunkSizeWarningLimit: 4096 },
});
