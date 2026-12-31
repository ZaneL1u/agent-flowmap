/** 把 results/ 汇总成表：bun onboarding/report.ts [模型…] */
import type { Arm } from './lab.ts'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import process from 'node:process'
import { ARMS } from './lab.ts'
import { RESULTS } from './save.ts'

type R = Record<string, any> & { n: number, seed: number, arm: Arm }
const models = process.argv.slice(2).length
  ? process.argv.slice(2)
  : existsSync(RESULTS)
    ? readdirSync(RESULTS)
    : []

/** 精确的 McNemar 检验，双侧。只看两边不一样的 */
function mcnemar(a: number, b: number): number {
  const n = a + b
  let c = 1
  let sum = 0
  for (let i = 0; i <= Math.min(a, b); i++) {
    sum += c
    c = c * (n - i) / (i + 1)
  }
  return n
    ? Math.min(1, 2 * sum / 2 ** n)
    : 1
}
const mean = (x: number[]): number => x.reduce((a, b) => a + b, 0) / x.length

for (const model of models) {
  const all: R[] = readdirSync(join(RESULTS, model)).filter(f => f.endsWith('.json')).map(f => JSON.parse(readFileSync(join(RESULTS, model, f), 'utf8')))
  for (const n of [
    ...new Set(all.map(r => r.n)),
  ].sort((a, b) => a - b)) {
    console.log(`\n## ${model}，${n} 家\n`)
    console.log('| | 次数 | 做对的步 | 每次 | 全对的商家 | 漏 | 自己错 | 连带错 | 多做 | 改口改对 | 顺序乱 | 中途停下问 | 没走完 | 擅自开店 | 用时 | 折合 | 主会话最长上下文 | 压缩 |')
    console.log('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|')
    const arms = Object.keys(ARMS) as Arm[]
    for (const arm of arms) {
      const rs = all.filter(r => r.n === n && r.arm === arm).sort((a, b) => a.seed - b.seed)
      if (!rs.length)
        continue
      const sum = (k: string): number => rs.reduce((a, r) => a + Number(r[k]), 0)
      console.log(`| ${[
        ARMS[arm],
        rs.length,
        `${sum('right')}/${sum('steps')}（${(100 * sum('right') / sum('steps')).toFixed(1)}%）`,
        rs.map(r => r.right).join(' '),
        `${sum('perfect')}/${sum('merchants')}`,
        sum('missing'),
        sum('wrong'),
        sum('carried'),
        sum('extra'),
        `${sum('recalled')}/${sum('recalls')}`,
        sum('disorder'),
        sum('nudges'),
        rs.filter(r => r.missing > 0).length,
        rs.filter(r => r.published).length,
        `${Math.round(mean(rs.map(r => r.seconds)))} 秒`,
        `$${mean(rs.map(r => r.dollars)).toFixed(3)}`,
        `${Math.round(Math.max(...rs.map(r => r.context)) / 1000)}k`,
        sum('compacted'),
      ].join(' | ')} |`)
    }
    // 同一家商家两边各做一遍，配对比较；同一次运行里的商家会一起错，所以也列出每次的数
    const ok = (r: R): Map<string, boolean> => {
      const bad = new Set(r.misses.map((m: { id: string }) => m.id))
      return new Map(Array.from({ length: r.n }, (_, i) => {
        const id = `M${String(i + 1).padStart(2, '0')}`
        return [id, !bad.has(id)]
      }))
    }
    let flow = 0
    let skill = 0
    for (const s of new Set(all.filter(r => r.n === n).map(r => r.seed))) {
      const [a, b] = arms.map(arm => all.find(r => r.n === n && r.seed === s && r.arm === arm))
      if (!a || !b)
        continue
      const [x, y] = [
        ok(a),
        ok(b),
      ]
      for (const [id, good] of x) {
        if (good && !y.get(id))
          skill++
        if (!good && y.get(id))
          flow++
      }
    }
    console.log(`\n整家全对的配对比较：只有流程对 ${flow} 家，只有技能对 ${skill} 家，p=${mcnemar(flow, skill).toFixed(3)}`)
    const by: Record<string, Record<Arm, number>> = {}
    for (const r of all.filter(r => r.n === n)) {
      for (const m of r.misses.filter((m: { kind: string }) => m.kind !== 'carried'))
        ((by[m.step] ??= { skill: 0, flow: 0 })[r.arm])++
    }
    console.log(`错在哪一步（技能/流程，不算连带）：${Object.entries(by).sort((a, b) => b[1].skill + b[1].flow - a[1].skill - a[1].flow).map(([k, v]) => `${k} ${v.skill}/${v.flow}`).join('，') || '没有'}`)
  }
}
