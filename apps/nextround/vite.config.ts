import { fileURLToPath } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  server: { port: 1420, strictPort: true },
  clearScreen: false,
  // The app reads the target platform; no other Tauri variable reaches the bundle.
  envPrefix: ['VITE_', 'TAURI_ENV_PLATFORM'],
});
