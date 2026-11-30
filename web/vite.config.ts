import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

export default defineConfig({
  plugins: [react()],
  // (addresses relative to the page: it may be under a path of a reverse proxy, docs/embedding.md)
  base: './',
  server: {
    proxy: {
      '/ws': { target: 'ws://127.0.0.1:8080', ws: true },
    },
  },
  build: {
    outDir: 'dist',
    // the interface, and Swagger UI of the REST API (crates/server/src/api.rs)
    rollupOptions: { input: { main: 'index.html', apidocs: 'api-docs.html' } },
    chunkSizeWarningLimit: 1500,
    // stacks reported by the interface can be resolved (maps are not referenced)
    sourcemap: 'hidden',
  },
})
