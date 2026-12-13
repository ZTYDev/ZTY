import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import svgLoader from 'vite-svg-loader'
import { resolve } from 'path'

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [vue(), svgLoader()],
  resolve: {
    alias: [
      {
        find: '@modrinth/ui/directives/tooltip.ts',
        replacement: resolve(__dirname, 'src/shims/modrinth-ui/directives/tooltip.ts'),
      },
      {
        find: '@modrinth/ui/directives/tooltip-styles.ts',
        replacement: resolve(__dirname, 'src/shims/modrinth-ui/directives/tooltip.ts'),
      },
      {
        find: '@modrinth/ui/src/utils/file-tree.ts',
        replacement: resolve(__dirname, 'src/shims/modrinth-ui/src/utils/file-tree.ts'),
      },
      {
        find: '@modrinth/ui',
        replacement: resolve(__dirname, 'src/shims/modrinth-ui/index.ts'),
      },
      {
        find: '@modrinth/assets',
        replacement: resolve(__dirname, 'src/shims/modrinth-assets/index.ts'),
      },
      { find: '@', replacement: resolve(__dirname, 'src') },
    ],
  },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: host || 'localhost',
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 5174,
        }
      : undefined,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  envPrefix: ['VITE_', 'TAURI_'],
  worker: {
    format: 'es',
  },
  build: {
    target: 'esnext',
    minify: !process.env.TAURI_ENV_DEBUG ? 'esbuild' : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    rollupOptions: {
      input: {
        main: resolve(__dirname, 'index.html'),
        overlay: resolve(__dirname, 'overlay.html'),
      },
    },
  },
})
