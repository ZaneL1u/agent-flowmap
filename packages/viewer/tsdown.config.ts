/** 打成一个离线可开的 HTML，由 Rust 用 include_str! 嵌进命令行。 */
import { readFile, writeFile } from 'node:fs/promises'
import { defineConfig } from 'tsdown'

const page = new URL('../../crates/flowmap/src/viewer.html', import.meta.url)

export default defineConfig({
  entry: 'src/main.ts',
  format: 'iife',
  platform: 'browser',
  target: 'es2022',
  minify: true,
  css: { minify: true },
  hooks: {
    'build:done': async ({ chunks }) => {
      const js = chunks.find(c => c.type === 'chunk')
      const css = chunks.find(c => c.type === 'asset' && c.fileName.endsWith('.css'))
      if (js?.type !== 'chunk' || css?.type !== 'asset')
        throw new Error(`应该正好打出一份脚本和一份样式，实际是：${chunks.map(c => c.fileName).join('、')}`)

      const html = (await readFile(new URL('src/index.html', import.meta.url), 'utf8'))
        .replace('/*CSS*/', () => String(css.source).trim())
        .replace('/*JS*/', () => js.code.trim())
      await writeFile(page, html)
    },
  },
})
