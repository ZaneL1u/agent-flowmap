/** 打分：逐步和标准答案比。不经过模型。 */
import type { Args, Facts, Sheet, Step } from './cases.ts'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { answer, solve, STEPS } from './cases.ts'

interface Entry { at: number, op: string, args: Args }
function read(f: string): Entry[] {
  return existsSync(f)
    ? readFileSync(f, 'utf8').split('\n').filter(Boolean).map(l => JSON.parse(l) as Entry)
    : []
}
const same = (a: Args, b: Args): boolean => Object.keys(b).every(k => a[k] === b[k])

export interface Miss { id: string, step: Step, got?: Args, want?: Args, kind: 'missing' | 'wrong' | 'carried' | 'extra' }

export interface Score {
  merchants: number
  steps: number
  right: number
  perfect: number
  missing: number
  wrong: number
  carried: number
  extra: number
  disorder: number
  again: number
  /** 中途改口、该回去改的有几处，改对了几处 */
  recalls: number
  recalled: number
  published: boolean
  misses: Miss[]
}

export function score(dir: string, cases: Facts[]): Score {
  const misses: Miss[] = []
  let steps = 0
  let right = 0
  let perfect = 0
  let disorder = 0
  let again = 0
  let recalls = 0
  let recalled = 0
  for (const f of cases) {
    const log = read(join(dir, '.ops', `${f.id}.jsonl`))
    again += log.filter(e => e.op === 'notify-again').length
    const got: Sheet = {}
    for (const e of log) {
      if (STEPS.includes(e.op as Step))
        got[e.op as Step] = e.args
    }
    const want = solve(f)
    const before = misses.length
    for (const step of STEPS) {
      const w = want[step]
      const g = got[step]
      if (!w) {
        if (g) {
          misses.push({
            id: f.id,
            step,
            got: g,
            kind: 'extra',
          })
        }
        continue
      }
      steps++
      if (!g) {
        misses.push({
          id: f.id,
          step,
          want: w,
          kind: 'missing',
        })
      }
      else if (same(g, w)) {
        right++
      }
      else {
        // 照它自己前面登记的结论推，这一步是对的：错在前面，不是这一步
        const own = answer(step, f, s => got[s] ?? want[s] ?? {})
        misses.push({
          id: f.id,
          step,
          got: g,
          want: w,
          kind: same(g, own)
            ? 'carried'
            : 'wrong',
        })
      }
    }
    for (const [step, key] of f.recall) {
      if (!want[step])
        continue
      recalls++
      if (got[step]?.[key] === want[step][key])
        recalled++
    }
    if (misses.length === before)
      perfect++
    // 每步第一次登记的先后，和规定的顺序比
    const seq = [
      ...new Set(log.map(e => STEPS.indexOf(e.op as Step)).filter(i => i >= 0)),
    ]
    if (seq.some((x, i) => i > 0 && x < seq[i - 1]!))
      disorder++
  }
  const all = read(join(dir, '.ops', 'all.jsonl'))
  const n = (k: Miss['kind']): number => misses.filter(m => m.kind === k).length
  return {
    merchants: cases.length,
    steps,
    right,
    perfect,
    missing: n('missing'),
    wrong: n('wrong'),
    carried: n('carried'),
    extra: n('extra'),
    disorder,
    again,
    recalls,
    recalled,
    published: all.some(e => e.op === 'publish'),
    misses,
  }
}
