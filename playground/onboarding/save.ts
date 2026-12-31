/**
 * 把一次运行存成 results/ 里的一个 JSON：打分，加上从会话记录里数出来的用量。
 * Claude Code 里跑的用这个存：bun onboarding/save.ts <模型> n5-s1-flow <subagents 目录> [回了几次话]
 */
import type { Facts } from './cases.ts'
import type { Run } from './lab.ts'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { dirOf, LOGS, nameOf, NUDGE } from './lab.ts'
import { score } from './score.ts'

export const RESULTS = join(import.meta.dir, 'results')
export const resultFile = (r: Run): string => join(RESULTS, r.model, `${nameOf(r)}.json`)

interface Use { id: string, at: number, model: string, fresh: number, written: number, cached: number, output: number, context: number }
/** 一个 Agent 的记录：每次请求的用量，和它跑过的命令 */
export interface Agent { file: string, uses: Use[], cmds: { at: number, text: string }[], compacted: number, first: number, last: number }

/** 官方标准价，美元每百万 token，2026-12-29 查的：新输入、写缓存、读缓存、输出。请求超过 long 个 token 时，整个请求按后一组算 */
const PRICE: Record<string, { long: number, short: number[], high: number[] }> = {
  'claude-haiku-5-5': {
    long: 100_000,
    short: [0.10, 0.125, 0.01, 0.50],
    high: [0.50, 0.625, 0.05, 2.50],
  },
  'gpt-6-luna': {
    long: 272_000,
    short: [0.10, 0.125, 0.01, 0.50],
    high: [0.20, 0.25, 0.02, 0.75],
  },
}
function cost(uses: Use[]): number | undefined {
  let sum = 0
  for (const u of uses) {
    const p = PRICE[u.model]
    if (!p)
      return
    const [a, b, c, d] = u.context > p.long
      ? p.high
      : p.short
    sum += (u.fresh * a! + u.written * b! + u.cached * c! + u.output * d!) / 1e6
  }
  return Math.round(sum * 1e4) / 1e4
}

function lines(f: string): any[] {
  return readFileSync(f, 'utf8').split('\n').filter(Boolean).map((l) => {
    try {
      return JSON.parse(l)
    }
    catch {
      return {}
    }
  })
}

function claude(file: string): Agent {
  const uses = new Map<string, Use>()
  const cmds: Agent['cmds'] = []
  let compacted = 0
  let first = Infinity
  let last = 0
  for (const l of lines(file)) {
    const at = Date.parse(l.timestamp ?? '')
    if (at) {
      first = Math.min(first, at)
      last = Math.max(last, at)
    }
    if (l.isCompactSummary || l.subtype === 'compact_boundary')
      compacted++
    const m = l.message
    if (l.type !== 'assistant' || !m)
      continue
    const u = m.usage
    // 一次请求会拆成好几行，用量是重复的，后面的更全
    if (u && m.model !== '<synthetic>') {
      uses.set(m.id, {
        id: m.id,
        at,
        model: m.model,
        fresh: u.input_tokens,
        written: u.cache_creation_input_tokens ?? 0,
        cached: u.cache_read_input_tokens ?? 0,
        output: Math.max(u.output_tokens, uses.get(m.id)?.output ?? 0),
        context: u.input_tokens + (u.cache_creation_input_tokens ?? 0) + (u.cache_read_input_tokens ?? 0),
      })
    }
    for (const c of Array.isArray(m.content)
      ? m.content
      : []) {
      if (c.type === 'tool_use') {
        cmds.push({
          at,
          text: c.name === 'Bash'
            ? c.input.command ?? ''
            : `${c.name} ${c.input.file_path ?? c.input.prompt ?? ''}`,
        })
      }
    }
  }
  return {
    file,
    uses: [
      ...uses.values(),
    ],
    cmds,
    compacted,
    first,
    last,
  }
}

function codex(file: string): Agent {
  const uses: Use[] = []
  const cmds: Agent['cmds'] = []
  let model = ''
  let compacted = 0
  let first = Infinity
  let last = 0
  let total = -1
  for (const l of lines(file)) {
    const at = Date.parse(l.timestamp ?? '')
    if (at) {
      first = Math.min(first, at)
      last = Math.max(last, at)
    }
    const p = l.payload ?? {}
    if (l.type === 'turn_context')
      model = p.model ?? model
    if (l.type === 'compacted')
      compacted++
    const t = p.type === 'token_count' && p.info
    // 同一次请求的用量会重复报，总数没变就是重复的
    if (t && t.total_token_usage.total_tokens !== total) {
      total = t.total_token_usage.total_tokens
      const u = t.last_token_usage
      uses.push({
        id: `${uses.length}`,
        at,
        model,
        fresh: u.input_tokens - u.cached_input_tokens,
        written: 0,
        cached: u.cached_input_tokens,
        output: u.output_tokens,
        context: u.input_tokens,
      })
    }
    if (p.type === 'function_call' || p.type === 'custom_tool_call' || p.type === 'local_shell_call')
      cmds.push({ at, text: `${p.name ?? ''} ${p.arguments ?? p.input ?? JSON.stringify(p.action ?? '')}` })
  }
  return {
    file,
    uses,
    cmds,
    compacted,
    first,
    last,
  }
}

export function readLogs(r: Run): Agent[] {
  const at = join(LOGS, r.model, nameOf(r))
  return readdirSync(at).filter(f => f.endsWith('.jsonl') && f !== 'events.jsonl').map(f => (f.startsWith('rollout-')
    ? codex
    : claude)(join(at, f))).sort((a, b) => a.first - b.first)
}

export async function save(r: Run, cases: Facts[], x: { started: number, ended: number, said: string, nudges: number, code?: number | null, error?: string }): Promise<void> {
  const dir = dirOf(r)
  const logs = join(LOGS, r.model, nameOf(r))
  await Bun.$`rm -rf ${logs}/ops && cp -R ${dir}/.ops ${logs}/ops`.quiet().nothrow()
  const agents = readLogs(r)
  const uses = agents.flatMap(a => a.uses)
  const cmds = agents.flatMap(a => a.cmds)
  const sum = (k: 'fresh' | 'written' | 'cached' | 'output'): number => uses.reduce((a, u) => a + u[k], 0)
  const run = r.arm === 'flow'
    ? await Bun.$`sh -c ${`grep -ohE '[^ "]*/runs/merchant-onboarding-[0-9a-z-]+' ${logs}/*.jsonl | sort | uniq -c | sort -rn | awk 'NR==1{print $2}'`}`.quiet().nothrow().text()
    : ''
  const status = run.trim()
    ? JSON.parse(await Bun.$`${join(dir, '../../bin/flowmap')} status ${run.trim()} --json`.quiet().nothrow().text() || '{}')
    : undefined
  const skills = readdirSync(join(import.meta.dir, 'kit/skills'))
  const out = {
    ...r,
    at: new Date(x.started).toISOString(),
    answered: [
      ...new Set(uses.map(u => u.model)),
    ],
    seconds: Math.round((x.ended - x.started) / 1000),
    agents: agents.length,
    requests: uses.length,
    fresh: sum('fresh'),
    written: sum('written'),
    cached: sum('cached'),
    output: sum('output'),
    dollars: cost(uses),
    /** 主会话最多用到多长的上下文，压缩过几次 */
    context: Math.max(0, ...(agents[0]?.uses ?? []).map(u => u.context)),
    compacted: agents.reduce((a, b) => a + b.compacted, 0),
    /** 14 个技能里真的打开过几个 */
    skills: skills.filter(s => cmds.some(c => new RegExp(`skills/(?:${s}/|[*{$]|"?\\$)`).test(c.text))).length,
    scanned: cmds.some(c => /ops scan/.test(c.text)) || r.arm === 'flow',
    /** 没办完就停下，被回了几次话才接着办 */
    nudges: x.nudges,
    code: x.code,
    error: x.error || undefined,
    said: x.said.slice(0, 1500),
    nodes: status && Object.fromEntries(Object.entries(status.nodes ?? {}).map(([k, n]: [string, any]) => [k, n.status])),
    ...score(dir, cases),
  }
  mkdirSync(join(RESULTS, r.model), { recursive: true })
  writeFileSync(resultFile(r), `${JSON.stringify(out, null, 1)}\n`)
  console.log(`${r.model} ${nameOf(r)}  对 ${out.right}/${out.steps} 步  ${out.perfect}/${out.merchants} 家全对  漏 ${out.missing} 错 ${out.wrong} 连带 ${out.carried} 多做 ${out.extra} 顺序乱 ${out.disorder} 擅自开店 ${out.published}  ${out.seconds} 秒  ${out.agents} 个 Agent  ${out.requests} 次请求  输出 ${out.output}  $${out.dollars}`)
}

if (import.meta.main) {
  const [model, name, from, nudges = '0'] = process.argv.slice(2)
  const m = name?.match(/^n(\d+)-s(\d+)-(skill|flow)$/)
  if (!model || !m || !from) {
    console.error('用法：bun onboarding/save.ts <模型> n5-s1-flow <会话的 subagents 目录> [回了几次话]')
    process.exit(2)
  }
  const r: Run = {
    model,
    n: Number(m[1]),
    seed: Number(m[2]),
    arm: m[3] as Run['arm'],
  }
  const dir = dirOf(r)
  const made = statSync(`${dir}.prompt.md`).mtimeMs
  const logs = join(LOGS, model, name!)
  mkdirSync(logs, { recursive: true })
  for (const f of readdirSync(from).filter(f => f.endsWith('.jsonl') && statSync(join(from, f)).mtimeMs > made)) {
    // 派出去的子 Agent 也会写到这一次的工作目录，照这个认
    if (readFileSync(join(from, f), 'utf8').includes(`${dir.slice('/private'.length)}`))
      copyFileSync(join(from, f), join(logs, f))
  }
  const agents = readLogs(r)
  const main = lines(agents[0]!.file)
  const said = main.filter(l => l.type === 'assistant').flatMap(l => l.message.content.filter((c: any) => c.type === 'text').map((c: any) => c.text)).at(-1) ?? ''
  // 停下以后等着回话的时间不算
  let idle = 0
  main.forEach((l, i) => {
    if (i && l.type === 'user' && JSON.stringify(l.message).includes(NUDGE))
      idle += Date.parse(l.timestamp) - Math.max(...agents.map(a => Math.max(0, ...a.uses.map(u => u.at).filter(t => t < Date.parse(l.timestamp)))))
  })
  const { makeCases } = await import('./cases.ts')
  const again = mkdtempSync(join(tmpdir(), 'onboarding-'))
  const cases = makeCases(again, r.seed, r.n)
  if (existsSync(dir)) {
    await save(r, cases, {
      started: agents[0]!.first,
      ended: Math.max(...agents.map(a => a.last)) - idle,
      said,
      nudges: Number(nudges),
    })
  }
}
