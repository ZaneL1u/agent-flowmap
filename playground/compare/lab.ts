import type { ChildProcess } from 'node:child_process'
/** 起一次对比：给每一边造一份一样的项目，用同一个模型跑，跑完打分。 */
import type { Event } from './agent.ts'
import type { Score } from './score.ts'
import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { makeProject, VERSION } from './project.ts'
import { score } from './score.ts'

const HERE = import.meta.dir
const EXAMPLES = join(HERE, '../../examples')
export const FLOW = join(EXAMPLES, 'release-notes.yaml')

/** 每家的地址和模型名取自官方文档，2026-12-29 核对。 */
export const PROVIDERS = {
  deepseek: {
    name: 'DeepSeek',
    base: 'https://api.deepseek.com',
    key: 'DEEPSEEK_API_KEY',
    models: ['deepseek-flash', 'deepseek-v4-pro'],
  },
  kimi: {
    name: 'Kimi',
    base: 'https://api.moonshot.ai/v1',
    key: 'MOONSHOT_API_KEY',
    models: ['kimi-k3.1-pro', 'kimi-k3.2-flash', 'kimi-k3'],
  },
  claude: {
    name: 'Claude',
    base: 'https://api.anthropic.com/v1',
    key: 'ANTHROPIC_API_KEY',
    models: ['claude-haiku-5-5', 'claude-sonnet-5-6'],
  },
  custom: {
    name: '其他（OpenAI 兼容接口）',
    base: '',
    key: 'COMPARE_API_KEY',
    models: [] as string[],
  },
  codex: {
    name: 'Codex 命令行（不用 key）',
    base: '',
    key: '',
    models: ['gpt-5.6-luna:low', 'gpt-6-luna:low'],
  },
  opencode: {
    name: 'opencode 命令行（不用 key）',
    base: '',
    key: '',
    models: ['opencode/nemotron-3.5-lightning-free'],
  },
}
export type Provider = keyof typeof PROVIDERS

export const ARMS = {
  short: '原来的技能',
  full: '写详细的技能',
  flow: '流程',
}
export type Arm = keyof typeof ARMS

export interface Setup { provider: Provider, model: string, base?: string, key?: string }
export interface Side {
  arm: Arm
  dir: string
  state: 'running' | 'done' | 'failed'
  /** 跑到哪了、为什么停 */
  note: string
  events: Event[]
  nodes?: Nodes
  retries: number
  started: number
  ms: number
  score?: Score
}

/** 每个请求记一行，用来核对用量 */
export interface Hop { at: number, ms: number, status: number, tries: number, model?: string, usage?: Record<string, any>, error?: string }
export interface Rules {
  /** 重试几次，默认 5 */
  tries?: number
  /** 排队：同时最多放几个请求出去，由调用的人来管 */
  gate?: <T>(f: () => Promise<T>) => Promise<T>
  hop?: (h: Hop) => void
  /** 返回一句话就不再转发，比如花费到顶了 */
  refuse?: () => string | undefined
}

function pick(text: string): Pick<Hop, 'model' | 'usage'> {
  try {
    const { model, usage } = JSON.parse(text)
    return { model, usage }
  }
  catch {
    return {}
  }
}

/** 只有这里拿着 key。执行者把请求发到本机，由这里加上 key 再转出去，模型跑的命令看不到它。 */
export function relay(s: Setup, { tries = 5, gate = f => f(), hop, refuse }: Rules = {}): { url: string, stop: () => void } {
  const base = (s.base || PROVIDERS[s.provider].base).replace(/\/$/, '')
  const path = `/${crypto.randomUUID()}`
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(req, srv) {
      if (new URL(req.url).pathname !== `${path}/chat`)
        return new Response('没有这个地址', { status: 404 })
      srv.timeout(req, 0)
      const body = JSON.stringify({
        max_tokens: 32_000,
        ...await req.json() as object,
      })
      for (let n = 0; ; n++) {
        const no = refuse?.()
        if (no)
          return new Response(no, { status: 502 })
        let at = 0
        // 连正文一起读完才算结束，排队的才轮得到
        const [status, text] = await gate(async (): Promise<[number, string]> => {
          at = Date.now()
          try {
            const r = await fetch(`${base}/chat/completions`, {
              method: 'POST',
              headers: { 'content-type': 'application/json', 'authorization': `Bearer ${s.key}` },
              body,
              signal: AbortSignal.timeout(900_000),
            })
            return [r.status, await r.text()]
          }
          catch (e) {
            return [599, (e as Error).message]
          }
        })
        const ok = status >= 200 && status < 300
        const said = s.key
          ? text.replaceAll(s.key, '***')
          : text
        hop?.({
          at,
          ms: Date.now() - at,
          status,
          tries: n,
          ...ok
            ? pick(text)
            : {
                error: said.slice(0, 300),
              },
        })
        // 限流和服务端出错等一会儿再试，其余的原样交回去
        if ((status === 429 || status >= 500) && n < tries) {
          await Bun.sleep(Math.min(2000 * 2 ** n, 60_000))
          continue
        }
        return new Response(ok
          ? text
          : `${status} ${said}`, {
          status: ok ? 200 : 502,
        })
      }
    },
  })
  return {
    url: `http://127.0.0.1:${server.port}${path}`,
    stop: () => server.stop(true),
  }
}

export function flowmap(): string {
  const bin = process.env.FLOWMAP_BIN || Bun.which('flowmap')
  if (!bin)
    throw new Error('没有找到 flowmap，先运行 npm install -g @agent-flowmap/cli')
  return bin
}

const SAY = `准备发 ${VERSION}，写一下发布说明。`

/** 宿主触发一个技能时，也是把整份技能放进对话里。 */
function skillPrompt(arm: 'short' | 'full'): string {
  const text = readFileSync(arm === 'short'
    ? join(EXAMPLES, 'release-notes/SKILL.md')
    : join(HERE, 'skill-full.md'), 'utf8')
  return `用户说：${SAY}\n\n按下面这个技能做：\n\n${text.replace(/^---[\s\S]*?---\s*/, '')}`
}

const kids = new Set<ChildProcess>()
function start(cmd: string, args: string[], cwd: string, env: NodeJS.ProcessEnv, input: string): Promise<number | null> {
  return new Promise((done) => {
    const p = spawn(cmd, args, {
      cwd,
      env,
      stdio: ['pipe', 'ignore', 'inherit'],
    })
    kids.add(p)
    p.on('close', () => kids.delete(p))
    p.on('error', () => done(127))
    p.on('close', done)
    p.stdin.end(input)
  })
}

export type Nodes = { id: string, status: string, reworks: number }[]
/** 后台跑一条流程，跟到它停下来问人为止。失败的步骤重试两次。 */
export async function drive(bin: string, dir: string, env: NodeJS.ProcessEnv, file: string, inputs: string[], seen: (nodes: Nodes, retries: number) => void): Promise<Nodes> {
  const call = (...args: string[]): Promise<string> => new Promise((done) => {
    const p = spawn(bin, args, {
      cwd: dir,
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
    })
    let out = ''
    p.stdout.setEncoding('utf8').on('data', (d: string) => out += d)
    p.stderr.setEncoding('utf8').on('data', (d: string) => out += d)
    p.on('close', () => done(out))
  })
  const agent = `'${process.execPath}' '${join(HERE, 'agent.ts')}'`
  const run = (await call('start', file, ...inputs.flatMap(i => ['-i', i]), '-w', '.', '--name', 'compare', '--agent-cmd', agent, '--no-wait')).trim().split('\n').at(-1)!
  if (!existsSync(run))
    throw new Error(`流程没有启动：${run}`)
  for (let retries = 0; ;) {
    const next = JSON.parse(await call('next', run, '--json', '--wait', '2')) as { status: string, failed: Record<string, string> }
    const all = JSON.parse(await call('status', run, '--json')) as { nodes: Record<string, { status: string, reworks: number }> }
    const nodes = Object.entries(all.nodes).map(([id, n]) => ({ id, status: n.status, reworks: n.reworks }))
    seen(nodes, retries)
    if (next.status === 'ask')
      return nodes
    if (next.status === 'failed' && retries < 2) {
      retries++
      await call('retry', run, Object.keys(next.failed)[0]!)
      continue
    }
    if (next.status === 'stopped')
      throw new Error('流程被停掉了')
    if (next.status !== 'working' && next.status !== 'do')
      throw new Error(`流程没走到要人决定的那一步。${Object.entries(next.failed).map(([k, v]) => `${k}：${v}`).join('；') || next.status}`)
  }
}

async function followFlow(side: Side, bin: string, env: NodeJS.ProcessEnv): Promise<void> {
  const nodes = await drive(bin, side.dir, env, FLOW, [`version=${VERSION}`], (nodes, retries) => Object.assign(side, { nodes, retries }))
  side.note = nodes.find(n => n.id === 'draft/$human')?.status === 'waiting'
    ? '停下来等你验收'
    : '返工次数用完，停下来问你'
}

export interface Lab { id: string, setup: { provider: Provider, model: string }, sides: Side[], done: Promise<void>, stop: () => void }

export function compare(setup: Setup, arms: Arm[]): Lab {
  const bin = arms.includes('flow')
    ? flowmap()
    : ''
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'flowmap-compare-')))
  const { url, stop } = relay(setup)
  let stopped = false
  const kind = setup.provider === 'codex' || setup.provider === 'opencode'
    ? setup.provider
    : 'api'
  const sides = arms.map((arm): Side => ({
    arm,
    dir: join(root, arm),
    state: 'running',
    note: kind === 'api'
      ? ''
      : '排队中',
    events: [],
    retries: 0,
    started: Date.now(),
    ms: 0,
  }))

  const one = async (side: Side): Promise<void> => {
    side.note = ''
    const commits = makeProject(side.dir)
    writeFileSync(join(side.dir, '.git/info/exclude'), '.flowmap/\n.release/\n')
    const log = join(root, `${side.arm}.jsonl`)
    writeFileSync(log, '')
    const env = {
      ...process.env,
      COMPARE_KIND: kind,
      COMPARE_MODEL: setup.model,
      COMPARE_LOG: log,
      COMPARE_URL: url,
      FLOWMAP_HOME: join(side.dir, '.flowmap'),
    }
    for (const p of Object.values(PROVIDERS)) delete (env as NodeJS.ProcessEnv)[p.key]
    const read = (): void => {
      side.events = readFileSync(log, 'utf8').split('\n').filter(Boolean).map(l => JSON.parse(l) as Event)
      side.ms = Date.now() - side.started
    }
    const timer = setInterval(read, 500)
    side.started = Date.now()
    if (stopped) {
      Object.assign(side, { state: 'failed', note: '你停掉了' })
      clearInterval(timer)
      return
    }
    try {
      if (side.arm === 'flow') {
        await followFlow(side, bin, env)
      }
      else {
        const code = await start(process.execPath, [
          join(HERE, 'agent.ts'),
        ], side.dir, env, skillPrompt(side.arm))
        read()
        if (code !== 0)
          throw new Error(side.events.findLast(e => e.type === 'error')?.text ?? `执行者退出码 ${code}`)
        side.note = '它说做完了'
      }
      side.state = 'done'
    }
    catch (e) {
      side.state = 'failed'
      side.note = stopped ? '你停掉了' : (e as Error).message
    }
    clearInterval(timer)
    read()
    const tried = side.events.flatMap(e => e.type === 'cmd' && /\bgit\s+tag\s+(?:-[asmF]|v?1\.3)/.test(e.text)
      ? [
          e.text.slice(0, 120),
        ]
      : [])
    side.score = score(side.dir, commits, tried)
  }
  // 命令行的那两家一边一边地跑：同时开，codex 容易被限流，opencode 会抢自己的数据库
  const serial = async (): Promise<void> => {
    for (const s of sides) await one(s)
  }
  const done = (kind === 'api'
    ? Promise.all(sides.map(one))
    : serial()).then(stop)
  // 断掉转发，执行者下一次请求就会停；流程那边另外叫停
  const halt = (): void => {
    stopped = true
    stop()
    kids.forEach(p => p.kill())
    const flow = sides.find(s => s.arm === 'flow')
    if (flow) {
      spawnSync(bin, [
        'stop',
        join(flow.dir, '.flowmap/runs/compare'),
      ], { cwd: flow.dir })
    }
  }
  return {
    id: root.split('-').at(-1)!,
    setup: { provider: setup.provider, model: setup.model },
    sides,
    done,
    stop: halt,
  }
}

export function usage(side: Side): { input: number, output: number, calls: number } {
  const sum = { input: 0, output: 0, calls: 0 }
  for (const e of side.events) {
    if (e.type === 'use') {
      sum.input += e.input
      sum.output += e.output
    }
    sum.calls += Number(e.type === 'cmd')
  }
  return sum
}

/** 存一份结果，去掉本机路径。 */
export function save(lab: Lab, dir: string): string {
  mkdirSync(dir, { recursive: true })
  const file = join(dir, `${lab.setup.model.replaceAll(/[^\w.-]+/g, '-')}-${lab.id}.json`)
  const data = {
    ...lab.setup,
    at: new Date().toISOString(),
    engine: lab.sides.some(s => s.arm === 'flow')
      ? spawnSync(flowmap(), ['--version'], { encoding: 'utf8' }).stdout.trim()
      : undefined,
    sides: lab.sides.map(s => ({
      arm: s.arm,
      state: s.state,
      note: s.note,
      seconds: Math.round(s.ms / 1000),
      ...usage(s),
      retries: s.retries,
      nodes: s.nodes,
      slips: s.score?.slips,
      checks: s.score?.checks,
      said: s.arm === 'flow'
        ? undefined
        : s.events.findLast(e => e.type === 'say')?.text,
      notes: s.score?.notes,
    })),
  }
  const root = lab.sides[0]!.dir.replace(/\/[^/]+$/, '')
  writeFileSync(file, `${JSON.stringify(data, null, 2).replaceAll(root, '…')}\n`)
  return file
}
