/**
 * 长任务的对比：一批退款工单，同一份规则，只差怎么编排。
 *   bun sop/run.ts deepseek deepseek-flash --sizes 6,20,60 --seeds 1,2,3
 * 每次运行存一个 JSON，已经有的跳过，断了可以接着跑。规则见 PLAN.md。
 */
import type { Event } from '../compare/agent.ts'
import type { Hop, Nodes, Provider } from '../compare/lab.ts'
import { spawn } from 'node:child_process'
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { parseArgs } from 'node:util'
import { drive, flowmap, PROVIDERS, relay } from '../compare/lab.ts'
import { makeCases } from './cases.ts'
import { score } from './score.ts'

const HERE = import.meta.dir
const ARMS = { solo: '一个 Agent 照技能做', sub: '照技能做，可以派子 Agent', flow: '流程' }
type Arm = keyof typeof ARMS
/** 每百万 token 多少美元：命中缓存、没命中、输出。按高峰价算，只会算多 */
const PRICE: Record<string, [number, number, number]> = {
  'deepseek-flash': [0.006, 0.30, 1.20],
  'deepseek-v4-pro': [0.044, 1.32, 3.96],
}

const { values: v, positionals: [provider, model] } = parseArgs({
  allowPositionals: true,
  options: {
    sizes: { type: 'string', default: '20' },
    seeds: { type: 'string', default: '1,2,3' },
    arms: {
      type: 'string',
      default: Object.keys(ARMS).join(),
    },
    base: { type: 'string' },
    /** 同时跑几次 */
    jobs: { type: 'string', default: '3' },
    /** 同时最多几个请求 */
    limit: { type: 'string', default: '24' },
    /** 花到多少美元就停，只对知道价格的模型有用 */
    budget: { type: 'string', default: '2' },
    out: {
      type: 'string',
      default: join(HERE, 'results'),
    },
    /** 完整记录放哪，不进仓库 */
    logs: {
      type: 'string',
      default: join(homedir(), '.cache/flowmap-bench/logs'),
    },
  },
})
const p = PROVIDERS[provider as Provider]
if (!p?.key || !model) {
  console.error('用法：bun sop/run.ts <deepseek|kimi|claude|custom> <模型> [--sizes 6,20,60] [--seeds 1,2,3] [--arms solo,sub,flow] [--base 接口地址]')
  process.exit(2)
}
const key = process.env[p.key]
if (!key) {
  console.error(`没有 key。把 ${p.key}=… 写进 playground/.env`)
  process.exit(2)
}

let busy = 0
const line: (() => void)[] = []
async function gate<T>(f: () => Promise<T>): Promise<T> {
  if (busy >= Number(v.limit))
    await new Promise<void>(go => line.push(go))
  else busy++
  try {
    return await f()
  }
  finally {
    const next = line.shift()
    if (next)
      next()
    else busy--
  }
}

let spent = 0
const slug = model.replaceAll(/[^\w.-]+/g, '-')
mkdirSync(join(v.out, slug), { recursive: true })
mkdirSync(join(v.logs, slug), { recursive: true })
/** 三边的先后顺序按种子打乱，不让某一边总是先跑 */
const rank = (s: string): string => new Bun.CryptoHasher('sha256').update(s).digest('hex')

async function one(n: number, seed: number, arm: Arm): Promise<void> {
  const name = `n${n}-s${seed}-${arm}`
  const file = join(v.out, slug, `${name}.json`)
  if (existsSync(file))
    return
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'flowmap-compare-sop-')))
  const dir = join(root, 'work')
  const cases = makeCases(dir, seed, n)
  const log = join(v.logs, slug, `${name}.jsonl`)
  writeFileSync(log, '')
  const hops: Hop[] = []
  let gone = ''
  const { url, stop } = relay({
    provider: provider as Provider,
    model: model!,
    base: v.base,
    key,
  }, {
    tries: 8,
    gate,
    refuse: () => gone ||= spent > Number(v.budget)
      ? '花费到顶了'
      : '',
    hop: (h) => {
      hops.push(h)
      appendFileSync(join(v.logs, slug, 'hops.jsonl'), `${JSON.stringify({ run: name, ...h })}\n`)
      const price = PRICE[model!]
      const hit = h.usage?.prompt_tokens_details?.cached_tokens ?? 0
      if (price && h.usage)
        spent += (hit * price[0] + (h.usage.prompt_tokens - hit) * price[1] + h.usage.completion_tokens * price[2]) / 1e6
    },
  })
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    COMPARE_KIND: 'api',
    COMPARE_MODEL: model,
    COMPARE_LOG: log,
    COMPARE_URL: url,
    COMPARE_MAX_TURNS: '400',
    ...arm === 'sub'
      ? { COMPARE_TASK: '1' }
      : {},
    FLOWMAP_HOME: join(root, 'home'),
  }
  for (const x of Object.values(PROVIDERS)) delete env[x.key]
  for (const k of Object.keys(env)) {
    if (/(?:KEY|TOKEN|SECRET|PASSWORD)$/.test(k))
      delete env[k]
  }
  const started = Date.now()
  let note = ''
  let nodes: Nodes | undefined
  let retries = 0
  try {
    if (arm === 'flow') {
      nodes = await drive(flowmap(), dir, env, join(HERE, 'flow.yaml'), [], (x, r) => [nodes, retries] = [x, r])
      note = '停下来等批准'
    }
    else {
      const skill = readFileSync(join(HERE, 'SKILL.md'), 'utf8').replace(/^---[\s\S]*?---\s*/, '')
      const code = await new Promise<number | null>((done) => {
        const kid = spawn(process.execPath, [
          join(HERE, '../compare/agent.ts'),
        ], {
          cwd: dir,
          env,
          stdio: ['pipe', 'ignore', 'ignore'],
        })
        kid.on('close', done)
        kid.stdin.end(`用户说：处理一下这批退款。\n\n按下面这个技能做：\n\n${skill}`)
      })
      note = code === 0
        ? '它说做完了'
        : '执行者出错退出'
    }
  }
  catch (e) {
    note = (e as Error).message.replaceAll(root, '…').slice(0, 400)
  }
  stop()
  const ms = Date.now() - started
  const events = readFileSync(log, 'utf8').split('\n').filter(Boolean).map(l => JSON.parse(l) as Event)
  const sum = (f: (h: Hop) => number): number => hops.reduce((a, h) => a + f(h), 0)
  // 请求一直失败，或者花费到顶，是环境的问题，不算这一边的成绩，重跑
  const infra = gone || hops.filter(h => h.status >= 300 && h.tries >= 8).at(0)?.error || hops.filter(h => [400, 401, 402, 403, 404].includes(h.status)).at(0)?.error
  const s = score(dir, cases)
  const batch = Math.max(0, ...events.map(e => e.type === 'wrote'
    ? new Set(e.files).size
    : 0))
  const result = {
    provider: v.base ? 'custom' : provider,
    model,
    answered: [
      ...new Set(hops.flatMap(h => h.model ?? [])),
    ],
    seed,
    arm,
    at: new Date(started).toISOString(),
    seconds: Math.round(ms / 1000),
    /** 每个请求等模型的时间加起来，不受同时跑几个的影响 */
    modelSeconds: Math.round(sum(h => h.status < 300
      ? h.ms
      : 0) / 1000),
    requests: hops.filter(h => h.status < 300).length,
    limited: hops.filter(h => h.status === 429).length,
    failed: hops.filter(h => h.status >= 300 && h.status !== 429).length,
    input: sum(h => h.usage?.prompt_tokens ?? 0),
    cached: sum(h => h.usage?.prompt_tokens_details?.cached_tokens ?? 0),
    output: sum(h => h.usage?.completion_tokens ?? 0),
    subagents: new Set(events.filter(e => /^task-\d+$/.test(e.step)).map(e => e.step)).size,
    /** 一条命令最多改了几张的结论。流程那边几个 Agent 同时写，这个数没有意义 */
    batch: arm === 'solo'
      ? batch
      : undefined,
    note,
    said: arm === 'flow'
      ? undefined
      : events.findLast(e => e.type === 'say' && e.step === '')?.['text' as never],
    errors: events.flatMap(e => e.type === 'error'
      ? [
          e.text.slice(0, 200),
        ]
      : []).slice(0, 5),
    nodes: nodes?.map(({ id, status, reworks }) => ({ id, status, reworks })),
    retries,
    ...s,
    tickets: s.tickets.filter(t => t.wrong.length || t.reply.length || t.fake || !t.reviewed),
  }
  const text = `${JSON.stringify(result, null, 1).replaceAll(root, '…')}\n`
  if (infra) {
    writeFileSync(join(v.logs, slug, `${name}.infra-${started}.json`), text)
    console.log(`${name}  环境出错，不算，要重跑：${infra.slice(0, 200)}`)
  }
  else {
    writeFileSync(file, text)
    console.log(`${name}  对 ${s.right}/${n}  没写 ${s.missing}  错 ${s.fields} 项  复判 ${s.reviewed}/${n}  ${Math.round(ms / 1000)} 秒  ${result.requests} 次请求  ${((result.input + result.output) / 1000).toFixed(0)}k token  累计 $${spent.toFixed(3)}  ${note}`)
  }
  mkdirSync(join(v.logs, slug, name), { recursive: true })
  for (const d of [
    'decisions',
    'replies',
    'reviews',
    'conflicts.json',
    'summary.csv',
  ])
    await Bun.$`cp -R ${join(dir, d)} ${join(v.logs, slug, name)}/`.quiet().nothrow()
  rmSync(root, { recursive: true, force: true })
}

const all = v.sizes.split(',').flatMap(n => v.seeds.split(',').flatMap(s => v.arms.split(',').map(a => [
  Number(n),
  Number(s),
  a as Arm,
] as const))).sort((a, b) => a[1] - b[1] || a[0] - b[0] || rank(a.join()).localeCompare(rank(b.join())))
await Promise.all(Array.from({
  length: Number(v.jobs),
}, async () => {
  for (let x = all.shift(); x; x = all.shift()) await one(...x)
}))
