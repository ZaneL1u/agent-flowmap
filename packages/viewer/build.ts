/** 打成一个离线可开的 HTML，由 Rust 用 include_str! 嵌进命令行。 */
import { readFileSync, writeFileSync } from 'node:fs'
import { build } from 'esbuild'

const at = (p: string): string => new URL(p, import.meta.url).pathname
const js = await build({ entryPoints: [at('src/main.ts')], bundle: true, minify: true, write: false, format: 'iife', target: 'es2022' })
const css = await build({ entryPoints: [at('src/style.css')], minify: true, write: false })
const html = readFileSync(at('src/index.html'), 'utf8')
  .replace('/*CSS*/', () => css.outputFiles[0]!.text.trim())
  .replace('/*JS*/', () => js.outputFiles[0]!.text.trim())
writeFileSync(at('../../crates/flowmap/src/viewer.html'), html)
console.log(`crates/flowmap/src/viewer.html ${Math.round(html.length / 1024)} KB`)
