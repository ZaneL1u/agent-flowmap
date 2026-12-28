import process from 'node:process'
import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [
    vue(),
  ],
  // 几个检查可能同时各起一个服务，缓存目录要分开
  cacheDir: process.env.VITE_CACHE_DIR || 'node_modules/.vite',
  optimizeDeps: {
    include: ['vue', 'vue-router'],
  },
})
