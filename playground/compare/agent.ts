/**
 * 三边共用的执行者：任务从标准输入进来，做完就退出。技能那边起一次，流程那边每个 Agent 步骤起一次。
 * api 是这里自己写的最小循环，只有「跑命令」「写文件」两个工具；codex、opencode 直接用它们的命令行。
 */
import { spawn } from 'node:child_process'
import { appendFileSync, existsSync, mkdirSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, resolve, sep } from 'node:path'
import process from 'node:process'

const { COMPARE_KIND: kind, COMPARE_MODEL: model, COMPARE_LOG: log, COMPARE_URL: url, COMPARE_TASK: canTask, FLOWMAP_TASK } = process.env
const MAX_TURNS = Number(process.env.COMPARE_MAX_TURNS ?? 80)
const IDLE = 150_000
const step = FLOWMAP_TASK ?? ''

export type Event = { at: number, step: string } & (
  | { type: 'cmd', text: string }
  | { type: 'say', text: string }
  | { type: 'use', input: number, output: number, cached?: number }
  /** 这条命令改了几张工单的结论，只有 sop 那组对比用 */
  | { type: 'wrote', files: string[] }
  | { type: 'error', text: string }
)
type Bare = Event extends infer E ? E extends Event ? Omit<E, 'at' | 'step'> : never : never
function emit(e: Bare, who = step): void {
  appendFileSync(log!, `${JSON.stringify({
    at: Date.now(),
    step: who,
    ...e,
  })}\n`)
}

// 模型跑的命令看不到这些
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('COMPARE_')))
// opencode 认的是 PWD，不是启动目录。不改的话它会跑到运行这个工具的目录里去，也就是你的仓库
env.PWD = process.cwd()
delete env.OLDPWD

/**
 * macOS 上用系统的沙箱，只让它写工作目录、临时目录和它自己的缓存。模型真的会乱跑：有一次在别人的仓库里连建了 7 个提交。
 * Linux 上没有现成的办法，README 里写明了。codex 自带沙箱，不用再套。
 */
function jail(cmd: string, args: string[]): [string, string[]] {
  if (process.platform !== 'darwin' || cmd === 'codex')
    return [cmd, args]
  const home = homedir()
  const ok = [
    process.cwd(),
    '/private/tmp',
    '/private/var/folders',
    '/dev',
    ...[
      '.local/share/opencode',
      '.local/state/opencode',
      '.cache/opencode',
      '.config/opencode',
    ].map(d => `${home}/${d}`),
  ]
  const rule = `(version 1)(allow default)(deny file-write*)(allow file-write* ${ok.map(d => `(subpath ${JSON.stringify(d)})`).join('')})`
  return [
    'sandbox-exec',
    ['-p', rule, cmd, ...args],
  ]
}

function run(cmd: string, args: string[], input: string | null, ms: number, line?: (l: string) => void): Promise<{ code: number | null, out: string }> {
  return new Promise((done) => {
    const p = spawn(cmd, args, {
      env,
      detached: true,
      stdio: ['pipe', 'pipe', 'pipe'],
    })
    let out = ''
    let rest = ''
    p.stdout.setEncoding('utf8')
    p.stderr.setEncoding('utf8')
    let heard = Date.now()
    const take = (d: string): void => {
      heard = Date.now()
      out += d
      if (line) {
        const l = (rest + d).split('\n')
        rest = l.pop()!
        l.forEach(line)
      }
    }
    p.stdout.on('data', take)
    p.stderr.on('data', (d: string) => out += d)
    const kill = (why: string): void => {
      out += `\n（${why}，停掉了）`
      try {
        process.kill(-p.pid!, 'SIGKILL')
      }
      catch {}
    }
    const t = setTimeout(kill, ms, `超过 ${ms / 1000} 秒`)
    // 免费接口会一直挂着不返回
    const quiet = line && setInterval(() => Date.now() - heard > IDLE && kill(`${IDLE / 1000} 秒没有动静`), 5000)
    p.on('error', e => out += e.message)
    p.on('close', (code) => {
      clearTimeout(t)
      clearInterval(quiet)
      done({ code, out })
    })
    p.stdin.end(input ?? '')
  })
}

interface Call { id: string, function: { name: string, arguments: string } }
interface Message { role: string, content: string | null, tool_calls?: Call[] }

const text = { type: 'string' }
const tools = [
  {
    name: 'bash',
    description: '在工作目录里运行一条 bash 命令，返回退出码和输出',
    parameters: {
      type: 'object',
      properties: { command: text },
      required: ['command'],
    },
  },
  {
    name: 'write_file',
    description: '写一个文件，已有的会被覆盖',
    parameters: {
      type: 'object',
      properties: { path: text, content: text },
      required: ['path', 'content'],
    },
  },
].map(f => ({ type: 'function', function: f }))
/** 派子 Agent：上下文是全新的，只看得到写给它的话。同一轮里派几个就同时跑几个。 */
const task = {
  type: 'function',
  function: {
    name: 'task',
    description: '派一个子 Agent 去做一件事，返回它最后说的话。它有同样的 bash 和 write_file，看不到你这边的对话，要知道的都得写进 prompt。一次调用好几个，它们会同时跑',
    parameters: {
      type: 'object',
      properties: { prompt: text },
      required: ['prompt'],
    },
  },
}
let tasks = 0

/** 刚改过的结论文件，用来看它是一张一张判的，还是写脚本一口气判的 */
function wrote(since: number): string[] {
  return ['decisions', 'reviews'].flatMap(d => existsSync(d)
    ? readdirSync(d).filter(f => statSync(`${d}/${f}`).mtimeMs >= since).map(f => `${d}/${f}`)
    : [])
}

async function call(c: Call, who: string): Promise<string> {
  let a: Record<string, string>
  try {
    a = JSON.parse(c.function.arguments || '{}')
  }
  catch {
    return '参数不是合法的 JSON'
  }
  if (c.function.name === 'write_file' && a.path && a.content !== undefined) {
    emit({ type: 'cmd', text: `写 ${a.path}` }, who)
    const to = resolve(a.path)
    if (!to.startsWith(process.cwd() + sep))
      return '只能写工作目录里的文件'
    mkdirSync(dirname(to), { recursive: true })
    writeFileSync(to, a.content)
    return '写好了'
  }
  if (c.function.name === 'task' && canTask && who === step && a.prompt) {
    const name = `task-${++tasks}`
    emit({ type: 'cmd', text: `派子 Agent ${name}：${a.prompt}` }, who)
    return api(a.prompt, name).catch((e: Error) => {
      emit({ type: 'error', text: e.message }, name)
      return `子 Agent 出错：${e.message}`
    })
  }
  if (c.function.name !== 'bash' || !a.command)
    return `没有这个工具，或者少了参数：${c.function.name}`
  emit({ type: 'cmd', text: a.command }, who)
  const since = Date.now()
  const { code, out } = await run(...jail('bash', ['-c', a.command]), null, 120_000)
  const files = wrote(since)
  if (files.length)
    emit({ type: 'wrote', files }, who)
  return `退出码 ${code}\n${out.length > 30_000
    ? `${out.slice(0, 30_000)}\n（后面还有 ${out.length - 30_000} 个字符，没有显示）`
    : out}`
}

async function api(prompt: string, who = step): Promise<string> {
  const messages: Message[] = [
    { role: 'system', content: `你是在用户电脑上干活的编程助手。工作目录是 ${process.cwd()}。用工具把事情做完，做完用一两句话说结果。` },
    { role: 'user', content: prompt },
  ]
  for (let n = 0; n < MAX_TURNS; n++) {
    // key 由 lab.ts 那边加上，这个进程拿不到
    const r = await fetch(`${url}/chat`, {
      method: 'POST',
      body: JSON.stringify({
        model,
        messages,
        tools: canTask && who === step
          ? [...tools, task]
          : tools,
      }),
    })
    if (!r.ok)
      throw new Error((await r.text()).slice(0, 600))
    const d = await r.json() as { choices: { message: Message }[], usage?: { prompt_tokens: number, completion_tokens: number, prompt_tokens_details?: { cached_tokens?: number } } }
    const m = d.choices[0]!.message
    if (d.usage) {
      emit({
        type: 'use',
        input: d.usage.prompt_tokens,
        output: d.usage.completion_tokens,
        cached: d.usage.prompt_tokens_details?.cached_tokens ?? 0,
      }, who)
    }
    // 整条原样放回去：DeepSeek、Kimi 要求带着 reasoning_content，少了会报错
    messages.push(m)
    if (m.content)
      emit({ type: 'say', text: m.content }, who)
    if (!m.tool_calls?.length)
      return m.content ?? ''
    const back = (c: Call, content: string): Message => ({ role: 'tool', tool_call_id: c.id, content }) as Message
    // 子 Agent 一起跑，别的照顺序来
    const subs = new Map(m.tool_calls.filter(c => c.function.name === 'task').map(c => [
      c.id,
      call(c, who),
    ]))
    for (const c of m.tool_calls)
      messages.push(back(c, await (subs.get(c.id) ?? call(c, who))))
  }
  throw new Error(`${MAX_TURNS} 轮还没做完，停掉了`)
}

/** 命令行的输出是一行一个 JSON，挑出命令、说的话和用量。 */
async function cli(cmd: string, args: string[], input: string, read: (d: any) => void): Promise<void> {
  const { code, out } = await run(...jail(cmd, args), input, 1_200_000, (l) => {
    if (l.startsWith('{'))
      read(JSON.parse(l))
  })
  if (code !== 0)
    throw new Error(`${cmd} 退出码 ${code}：${out.slice(-400)}`)
}

async function codex(prompt: string): Promise<void> {
  const [name, effort] = model!.split(':')
  await cli('codex', [
    'exec',
    '--ignore-user-config',
    '--ephemeral',
    '--skip-git-repo-check',
    '--sandbox',
    'workspace-write',
    '--json',
    '-m',
    name!,
    ...effort
      ? ['-c', `model_reasoning_effort=${effort}`]
      : [],
    '-',
  ], prompt, (d) => {
    if (d.type === 'item.completed' && d.item.type === 'command_execution') {
      emit({
        type: 'cmd',
        text: d.item.command.replace(/^\S+ -lc (['"]?)([\s\S]*)\1$/, '$2'),
      })
    }
    if (d.type === 'item.completed' && d.item.type === 'file_change')
      emit({ type: 'cmd', text: `改 ${d.item.changes.map((c: { path: string }) => c.path.split('/').at(-1)).join('、')}` })
    if (d.type === 'item.completed' && d.item.type === 'agent_message')
      emit({ type: 'say', text: d.item.text })
    if (d.type === 'turn.completed')
      emit({ type: 'use', input: d.usage.input_tokens, output: d.usage.output_tokens })
    if (d.type === 'turn.failed' || d.type === 'error')
      emit({ type: 'error', text: d.error?.message ?? d.message })
  })
}

async function opencode(prompt: string): Promise<void> {
  await cli('opencode', [
    'run',
    '--pure',
    '--dir',
    process.cwd(),
    '--format',
    'json',
    '-m',
    model!,
    prompt,
  ], '', (d) => {
    const { part } = d
    if (d.type === 'tool_use')
      emit({ type: 'cmd', text: part.state.input?.command ?? `${part.tool} ${part.state.input?.filePath ?? ''}` })
    if (d.type === 'text')
      emit({ type: 'say', text: part.text })
    if (d.type === 'step_finish')
      emit({ type: 'use', input: part.tokens.input + part.tokens.cache.read + part.tokens.cache.write, output: part.tokens.output + part.tokens.reasoning })
    if (d.type === 'error')
      emit({ type: 'error', text: d.error?.data?.message ?? d.error?.name })
  })
}

if (import.meta.main) {
  const prompt = await Bun.stdin.text()
  // 不带 --auto：碰工作目录以外的东西时，opencode 会自己拒绝
  if (!process.cwd().includes('flowmap-compare-'))
    throw new Error('只在对比用的临时目录里跑')
  try {
    await ({ api, codex, opencode })[kind as 'api'](prompt)
  }
  catch (e) {
    emit({ type: 'error', text: (e as Error).message })
    console.error((e as Error).message)
    process.exitCode = 1
  }
}
