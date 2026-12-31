/**
 * bun compare/run.ts                               打开页面，在页面上填 key
 * bun compare/run.ts deepseek deepseek-flash -n 3  直接在终端里跑，key 从 .env 读，结果存进 results/
 */
import type { Arm, Provider } from './lab.ts'
import { join } from 'node:path'
import process from 'node:process'
import { parseArgs } from 'node:util'
import { ARMS, compare, PROVIDERS, save, usage } from './lab.ts'
import { serve } from './serve.ts'

const { values, positionals: [provider, model] } = parseArgs({
  allowPositionals: true,
  options: {
    n: { type: 'string', short: 'n', default: '1' },
    arms: {
      type: 'string',
      default: Object.keys(ARMS).join(),
    },
    base: { type: 'string' },
    port: { type: 'string', default: '8791' },
    out: {
      type: 'string',
      default: join(import.meta.dir, 'results'),
    },
  },
})

if (!provider) {
  serve(Number(values.port), values.out)
}
else {
  const p = PROVIDERS[provider as Provider]
  const arms = values.arms.split(',') as Arm[]
  if (!p || !model || arms.some(a => !(a in ARMS))) {
    console.error(`用法：bun compare/run.ts <${Object.keys(PROVIDERS).join('|')}> <模型> [-n 次数] [--arms short,full,flow] [--base 接口地址]`)
    process.exit(2)
  }
  const key = p.key ? process.env[p.key] : undefined
  if (p.key && !key) {
    console.error(`没有 key。把 ${p.key}=… 写进 playground/.env`)
    process.exit(2)
  }
  for (let n = 1; n <= Number(values.n); n++) {
    const lab = compare({
      provider: provider as Provider,
      model,
      base: values.base,
      key,
    }, arms)
    await lab.done
    for (const s of lab.sides) {
      const u = usage(s)
      const ok = s.score!.checks.filter(c => c.ok).length
      console.log(`${n}  ${ARMS[s.arm]}  做到 ${ok}/${s.score!.checks.length} 句，${s.score!.slips} 处问题  ${Math.round(s.ms / 1000)} 秒  ${((u.input + u.output) / 1000).toFixed(0)}k token  ${s.note}`)
      for (const c of s.score!.checks) c.bad.forEach(b => console.log(`     ✗ ${b}`))
    }
    console.log(`   ${save(lab, values.out)}`)
  }
}
