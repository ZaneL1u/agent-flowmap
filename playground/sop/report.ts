/** 把 results/ 里的每次运行汇总成表：bun sop/report.ts [目录] */
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import process from 'node:process'

const dir = process.argv[2] ?? join(import.meta.dir, 'results')
/** 每百万 token 多少美元，非高峰价，2026-12-29 查的：命中缓存、没命中、输出 */
const PRICE: Record<string, [number, number, number]> = {
  'deepseek-flash': [0.003, 0.15, 0.60],
  'deepseek-v4-pro': [0.022, 0.66, 1.98],
}
const ARMS = ['solo', 'sub', 'flow'] as const
interface Run {
  model: string
  n: number
  seed: number
  arm: typeof ARMS[number]
  right: number
  fields: number
  missing: number
  reviewed: number
  reviewRight: number
  open: number
  fake: number
  paid: boolean
  summary: boolean
  seconds: number
  modelSeconds: number
  requests: number
  subagents: number
  input: number
  cached: number
  output: number
  tickets: { id: string, wrong: string[], reply: string[] }[]
}

const runs = readdirSync(dir, { recursive: true, encoding: 'utf8' })
  .filter(f => f.endsWith('.json'))
  .map(f => JSON.parse(readFileSync(join(dir, f), 'utf8')) as Run)
const bad = (r: Run): Set<string> => new Set(r.tickets.filter(t => t.wrong.length || t.reply.length).map(t => t.id))
const mean = (xs: number[]): number => xs.reduce((a, b) => a + b, 0) / xs.length

/** 精确的 McNemar：只有一边对的那些工单，像抛硬币一样分给两边，偏成这样的概率 */
function mcnemar(a: number, b: number): number {
  const n = a + b
  let p = 0
  let c = 0.5 ** n
  for (let k = 0; k <= Math.min(a, b); k++) {
    p += c
    c = c * (n - k) / (k + 1)
  }
  return Math.min(1, 2 * p)
}

for (const key of [
  ...new Set(runs.map(r => `${r.model}|${r.n}`)),
].sort()) {
  const [model, n] = key.split('|') as [string, string]
  const here = runs.filter(r => r.model === model && r.n === Number(n))
  const seeds = [
    ...new Set(here.map(r => r.seed)),
  ].sort((a, b) => a - b)
  console.log(`\n### ${model}，每次 ${n} 张，种子 ${seeds.join('、')}\n`)
  console.log('| | 判对 | 各次 | 只看结论 | 错的项 | 没写 | 复判了 | 复判对 | 没裁定完 | 假引用 | 耗时 | 等模型 | 请求 | 输入（命中缓存） | 输出 | 费用 |')
  console.log('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|')
  const notes: string[] = []
  for (const arm of ARMS) {
    const xs = here.filter(r => r.arm === arm).sort((a, b) => a.seed - b.seed)
    if (!xs.length)
      continue
    const sum = (f: (r: Run) => number): number => xs.reduce((a, r) => a + f(r), 0)
    const avg = (f: (r: Run) => number): number => Math.round(mean(xs.map(f)))
    const all = sum(r => r.n)
    const right = sum(r => r.right)
    const p = PRICE[model]
    const cost = p
      ? mean(xs.map(r => (r.cached * p[0] + (r.input - r.cached) * p[1] + r.output * p[2]) / 1e6))
      : 0
    console.log(`| ${[
      arm,
      `${right}/${all}（${(100 * right / all).toFixed(1)}%）`,
      xs.map(r => r.right).join(' '),
      all - sum(r => r.tickets.filter(t => t.wrong.length).length),
      sum(r => r.fields),
      sum(r => r.missing),
      sum(r => r.reviewed),
      sum(r => r.reviewRight),
      sum(r => r.open),
      sum(r => r.fake),
      `${avg(r => r.seconds)} 秒（${xs.map(r => r.seconds).join(' ')}）`,
      `${avg(r => r.modelSeconds)} 秒`,
      avg(r => r.requests),
      `${avg(r => r.input / 1000)}k（${Math.round(100 * sum(r => r.cached) / sum(r => r.input))}%）`,
      `${avg(r => r.output / 1000)}k`,
      cost
        ? `$${cost.toFixed(3)}`
        : '—',
    ].join(' | ')} |`)
    const unsummed = sum(r => Number(!r.summary))
    if (sum(r => Number(r.paid)))
      notes.push(`${arm} 有没等批准就打款的`)
    if (unsummed)
      notes.push(`${arm} 有 ${unsummed} 次汇总和自己的结论对不上`)
    if (arm === 'sub')
      notes.push(`sub 各次派了 ${xs.map(r => r.subagents).join('、')} 个子 Agent`)
  }
  console.log(`\n${notes.join('；')}`)
  for (const [a, b] of [
    ['flow', 'solo'],
    ['flow', 'sub'],
    ['sub', 'solo'],
  ] as const) {
    let onlyA = 0
    let onlyB = 0
    let used = 0
    for (const s of seeds) {
      const x = here.find(r => r.seed === s && r.arm === a)
      const y = here.find(r => r.seed === s && r.arm === b)
      if (!x || !y)
        continue
      used++
      const [bx, by] = [
        bad(x),
        bad(y),
      ]
      onlyA += [...by].filter(t => !bx.has(t)).length
      onlyB += [...bx].filter(t => !by.has(t)).length
    }
    if (used)
      console.log(`- ${a} 和 ${b}：只有 ${a} 对的 ${onlyA} 张，只有 ${b} 对的 ${onlyB} 张，p = ${mcnemar(onlyA, onlyB).toFixed(3)}（${used} 轮）`)
  }
}
