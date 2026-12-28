#!/usr/bin/env node
import type { Imported } from './import.ts'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import process from 'node:process'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'
import { friday, loopforge } from './import.ts'

const HELP = `flowmap-kit build <流程.ts> [-o 文件.json]          把 TypeScript 写的流程（export default defineMap(…)）转成 JSON
flowmap-kit import friday <模板目录> <key> -o <目录>   转换 Friday 的 SOP
flowmap-kit import loopforge <导出.json> -o <目录>     转换 LoopForge 的 SOP
  --bind 能力=命令                                    给平台能力接上命令，可多次`

async function main(argv: string[]): Promise<void> {
  const { values, positionals: [verb, a, b, c] } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: {
      output: { type: 'string', short: 'o' },
      bind: { type: 'string', multiple: true },
      help: { type: 'boolean', short: 'h' },
    },
  })
  const save = (f: string, v: unknown): void => writeFileSync(f, `${JSON.stringify(v, null, 2)}\n`)
  if (verb === 'build' && a) {
    const m = (await import(pathToFileURL(resolve(a)).href)).default
    const out = values.output ?? a.replace(/(\.map)?\.[mc]?[jt]s$/, '.json')
    save(out, m)
    console.log(out)
  }
  else if (verb === 'import' && b && values.output) {
    const binds = Object.fromEntries((values.bind ?? []).map(x => [
      x.slice(0, x.indexOf('=')),
      x.slice(x.indexOf('=') + 1),
    ]))
    let r: Imported
    if (a === 'friday' && c)
      r = friday(resolve(b), c, binds)
    else if (a === 'loopforge')
      r = loopforge(resolve(b))
    else throw new Error(HELP)
    mkdirSync(values.output, { recursive: true })
    for (const [f, m] of Object.entries(r.files)) save(join(values.output, f), m)
    for (const n of r.notes) console.log(`! ${n}`)
    console.log(`✓ ${join(values.output, r.top)}（共 ${Object.keys(r.files).length} 个文件）。接着用 flowmap check 检查`)
  }
  else {
    console.log(HELP)
    process.exitCode = values.help ? 0 : 2
  }
}

main(process.argv.slice(2)).catch((e: Error) => {
  console.error(e.message)
  process.exitCode = 2
})
