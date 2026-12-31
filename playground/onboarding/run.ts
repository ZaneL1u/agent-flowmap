/**
 * 用 Codex 命令行跑：bun onboarding/run.ts gpt-6-luna --sizes 1,5,20 --seeds 1,2,3 --jobs 3
 * 每次运行存一个 JSON，已经有的跳过，断了可以接着跑。规则见 PLAN.md。
 */
import type { Arm } from './lab.ts'
import { spawn } from 'node:child_process'
import { copyFileSync, createWriteStream, existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { parseArgs } from 'node:util'
import { ARMS, left, LOGS, nameOf, NUDGE, prepare } from './lab.ts'
import { resultFile, save } from './save.ts'

const { values: v, positionals: [model] } = parseArgs({
  allowPositionals: true,
  options: {
    sizes: { type: 'string', default: '1,5' },
    seeds: { type: 'string', default: '1,2,3' },
    arms: {
      type: 'string',
      default: Object.keys(ARMS).join(),
    },
    effort: { type: 'string', default: 'medium' },
    jobs: { type: 'string', default: '3' },
    /** 一次最多跑几分钟 */
    minutes: { type: 'string', default: '120' },
  },
})
if (!model) {
  console.error('用法：bun onboarding/run.ts <Codex 里的模型> [--sizes 1,5,20] [--seeds 1,2,3] [--arms skill,flow] [--effort medium] [--jobs 3]')
  process.exit(2)
}

const SESSIONS = join(process.env.CODEX_HOME ?? join(homedir(), '.codex'), 'sessions')
/** 主会话和它派出来的子 Agent 各有一份记录，都抄一份走：用量和做了什么都在里面 */
function collect(id: string, to: string, since: number): string[] {
  mkdirSync(to, { recursive: true })
  const ids: string[] = []
  const days = new Set([
    since,
    Date.now(),
  ].map(t => new Date(t - new Date(t).getTimezoneOffset() * 60_000).toISOString().slice(0, 10).replaceAll('-', '/')))
  for (const d of days) {
    const at = join(SESSIONS, d)
    for (const f of existsSync(at)
      ? readdirSync(at)
      : []) {
      const m = f.match(/([0-9a-f-]{36})\.jsonl$/)
      if (!m)
        continue
      // 第一行写着它属于哪个会话
      const head = readFileSync(join(at, f), 'utf8').split('\n', 1)[0]!
      if (m[1] !== id && !head.includes(id))
        continue
      copyFileSync(join(at, f), join(to, f))
      ids.push(m[1]!)
    }
  }
  return ids
}

async function one(n: number, seed: number, arm: Arm): Promise<void> {
  const r = { model: model!, n, seed, arm }
  if (existsSync(resultFile(r)))
    return
  const { dir, prompt, cases } = prepare(r)
  const logs = join(LOGS, model!, nameOf(r))
  mkdirSync(logs, { recursive: true })
  const started = Date.now()
  let id = ''
  let said = ''
  let error = ''
  /** 最后一次有动静的时间，空等的那段不算进用时 */
  let last = started
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/(?:KEY|TOKEN|SECRET|PASSWORD)$/.test(k) && !k.startsWith('CLAUDE')))
  const out = createWriteStream(join(logs, 'events.jsonl'))
  const turn = (input: string): Promise<number | null> => new Promise((done) => {
    const p = spawn('codex', [
      'exec',
      ...id
        ? ['resume', id]
        : [],
      '--ignore-user-config',
      '--skip-git-repo-check',
      '-c',
      'sandbox_mode="workspace-write"',
      '--json',
      '-m',
      model!,
      '--effort',
      v.effort,
      '-',
    ], {
      cwd: dir,
      env,
      stdio: ['pipe', 'pipe', 'pipe'],
    })
    let rest = ''
    let asked = false
    let hung = false
    last = Date.now()
    p.stdout.setEncoding('utf8').on('data', (d: string) => {
      out.write(d)
      last = Date.now()
      const l = (rest + d).split('\n')
      rest = l.pop()!
      for (const x of l.filter(x => x.startsWith('{'))) {
        const e = JSON.parse(x)
        id ||= e.thread_id ?? ''
        if (e.type === 'item.completed' && e.item.type === 'agent_message')
          said = e.item.text
        // 新版 Codex 会用这个工具提问，然后一直等人回答；这里没有人能答，问完两分钟没动静就当它停下了
        asked ||= e.item?.tool === 'request_user_input_async'
        if (e.type === 'turn.failed' || e.type === 'error')
          error = e.error?.message ?? e.message
      }
    })
    p.stderr.setEncoding('utf8').on('data', (d: string) => out.write(d))
    const t = setTimeout(() => p.kill('SIGTERM'), Number(v.minutes) * 60_000)
    const idle = setInterval(() => {
      if (asked && !hung && Date.now() - last > 120_000)
        hung = p.kill('SIGTERM')
    }, 5_000)
    p.on('close', (c) => {
      clearTimeout(t)
      clearInterval(idle)
      done(hung
        ? 0
        : c)
    })
    p.stdin.end(input)
  })
  let code = await turn(prompt)
  let nudges = 0
  while (code === 0 && nudges < 2 && left(r)) {
    nudges++
    code = await turn(NUDGE)
  }
  out.end()
  const ids = id
    ? collect(id, logs, started)
    : []
  await save(r, cases, {
    started,
    ended: last,
    said,
    nudges,
    code,
    error: error.slice(0, 300),
  })
  // 只删这一次自己建的会话，免得堆在用户的 Codex 里
  for (const x of ids.toReversed())
    await Bun.$`codex delete --force ${x}`.quiet().nothrow()
}

const rank = (s: string): string => new Bun.CryptoHasher('sha256').update(s).digest('hex')
const all = v.sizes.split(',').flatMap(n => v.seeds.split(',').flatMap(s => v.arms.split(',').map(a => [
  Number(n),
  Number(s),
  a as Arm,
] as const))).sort((a, b) => a[0] - b[0] || a[1] - b[1] || rank(a.join()).localeCompare(rank(b.join())))
await Promise.all(Array.from({
  length: Number(v.jobs),
}, async () => {
  for (let x = all.shift(); x; x = all.shift()) await one(...x)
}))
