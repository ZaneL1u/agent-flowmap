/**
 * 首页标题用思源黑体 Black。整套字体有十几兆，这里只取标题里出现过的字。
 *
 * 改了首页的 h1、h2 之后重新运行：bun docs/.vitepress/headline-font.ts
 */
import { Buffer } from 'node:buffer'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import process from 'node:process'
import subsetFont from 'subset-font'

const FONT = 'https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf'

const theme = join(import.meta.dirname, 'theme')
const vue = readdirSync(theme).filter(f => f.endsWith('.vue')).map(f => readFileSync(join(theme, f), 'utf8')).join('\n')
const heads = [
  ...vue.matchAll(/<h[12][^>]*>([\s\S]*?)<\/h[12]>/g),
].map(m => m[1]!.replace(/<[^>]*>|\s/g, ''))
const text = [
  ...new Set(heads.join('')),
].sort().join('')

async function main(): Promise<void> {
  const full = Buffer.from(await (await fetch(FONT)).arrayBuffer())
  const part = await subsetFont(full, `${text} `, {
    targetFormat: 'woff2',
    variationAxes: { wght: 900 },
  })
  writeFileSync(join(import.meta.dirname, '../public/fonts/headline.woff2'), part)
  process.stdout.write(`${text.length} 个字，${(part.length / 1024).toFixed(1)} KB：${text}\n`)
}
void main()
