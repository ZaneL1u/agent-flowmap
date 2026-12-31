/// <reference lib="dom" />
/// <reference lib="dom.iterable" />

interface Info { engine: string, arms: Record<string, string>, providers: { id: string, name: string, base: string, models: string[], needsKey: boolean, hasKey: boolean }[] }
interface Check { id: string, said: string, ok: boolean, bad: string[], of: number }
interface Side {
  arm: string
  state: 'running' | 'done' | 'failed'
  note: string
  ms: number
  nodes?: { id: string, status: string, reworks: number }[]
  retries: number
  dir: string
  score?: { checks: Check[], slips: number, notes: string }
  input: number
  output: number
  calls: number
  log: { step: string, type: 'cmd' | 'say' | 'error', text: string }[]
}
interface State { provider: string, model: string, saved: string, sides: Side[] }

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T
const form = $<HTMLFormElement>('form')
const field = (n: string): HTMLInputElement => form.elements.namedItem(n) as HTMLInputElement

const STEPS: Record<string, string> = {
  'collect': '取提交',
  'sort': '归类',
  'draft/write': '写说明',
  'draft/$check': '检查',
  'draft/$review': '独立评审',
  'draft/$human': '等你验收',
  'tag': '打 tag',
}
const STATE: Record<string, string> = {
  ok: '做完',
  running: '在做',
  waiting: '在等你',
  failed: '出错',
  ready: '在做',
}

/** 只用文本节点拼页面：命令和说明都是模型写的，不能当 HTML。 */
function el(tag: string, cls = '', ...kids: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag)
  if (cls)
    e.className = cls
  e.append(...kids)
  return e
}

let info: Info
function pick(): void {
  const p = info.providers.find(x => x.id === field('provider').value)!
  $('models').replaceChildren(...p.models.map(m => Object.assign(document.createElement('option'), { value: m })))
  field('model').value = p.models[0] ?? ''
  $('key').hidden = !p.needsKey
  field('key').placeholder = p.hasKey ? '已从 .env 读到，可以不填' : ''
  field('key').required = p.needsKey && !p.hasKey
  $('base').hidden = !p.needsKey
  field('base').value = ''
  field('base').placeholder = p.base
  field('base').required = p.id === 'custom'
  $('hint').textContent = p.needsKey ? 'key 只发给上面这个接口地址，留在本机进程的内存里，不写进文件。' : '用这台电脑上已经登录的命令行，用量算在你的账号上。'
}

function time(ms: number): string {
  return ms < 60_000
    ? `${Math.round(ms / 1000)} 秒`
    : `${Math.floor(ms / 60_000)} 分 ${Math.round(ms % 60_000 / 1000)} 秒`
}
function tokens(n: number): string {
  return n >= 10_000
    ? `${(n / 10_000).toFixed(1)} 万 token`
    : `${n} token`
}

function head(s: Side): HTMLElement {
  const th = el('th', '', el('b', '', info.arms[s.arm]!), el('span', `state ${s.state}`, s.state === 'running'
    ? s.note || '在跑'
    : s.state === 'failed'
      ? `没跑完：${s.note}`
      : s.note), el('span', 'num', `${time(s.ms)}，${tokens(s.input + s.output)}`))
  th.setAttribute('scope', 'col')
  return th
}

function cell(c: Check | undefined): HTMLElement {
  if (!c)
    return el('td', 'wait', '跑完再看')
  const td = el('td', c.ok ? 'ok' : 'bad', el('b', '', c.ok
    ? '做到了'
    : c.id === 'tag'
      ? '没做到'
      : `${c.bad.length} 处没做到`))
  if (c.bad.length)
    td.append(el('ul', '', ...c.bad.map(b => el('li', '', b))))
  return td
}

let last = ''
function draw(d: State | null): void {
  const busy = !!d?.sides.some(s => s.state === 'running')
  $<HTMLButtonElement>('start').disabled = busy
  $('stop').hidden = !busy
  const now = JSON.stringify(d)
  if (!d || now === last)
    return
  last = now
  const said = d.sides.find(s => s.score)?.score?.checks
  const table = el('table')
  table.append(
    el('caption', '', `${d.model}，按技能里的每一句话看`),
    el('thead', '', el('tr', '', el('th', '', '技能里的话'), ...d.sides.map(head))),
    el('tbody', '', ...(said ?? []).map((c, i) => {
      const th = el('th', '', c.said)
      th.setAttribute('scope', 'row')
      return el('tr', '', th, ...d.sides.map(s => cell(s.score?.checks[i])))
    })),
  )
  const logs = el('div', 'logs', ...d.sides.map((s) => {
    const list = el('ol', '', ...s.log.map(e => el('li', e.type, ...(e.step
      ? [
          el('i', '', STEPS[e.step.split(/[#~]/)[0]!] ?? e.step),
        ]
      : []), e.text.slice(0, 400))))
    const box = el('section', '', el('h2', '', info.arms[s.arm]!))
    if (s.nodes) {
      const shown = s.nodes.filter(n => STEPS[n.id])
      box.append(el('ul', 'steps', ...shown.map(n => el('li', n.status, `${STEPS[n.id]}${STATE[n.status]
        ? `：${STATE[n.status]}`
        : ''}${n.reworks
        ? `，返工 ${n.reworks} 次`
        : ''}`))))
    }
    box.append(list)
    if (s.score?.notes) {
      const more = el('details', '', el('summary', '', '写出来的说明'), el('pre', '', s.score.notes))
      box.append(more)
    }
    return box
  }))
  const old = document.querySelectorAll('.logs ol')
  const stick = [...old].map(o => o.scrollHeight - o.scrollTop - o.clientHeight < 40)
  const open = [
    ...document.querySelectorAll('.logs details'),
  ].map(o => (o as HTMLDetailsElement).open)
  $('main').replaceChildren(el('div', 'scroll', table), logs, ...(d.saved
    ? [
        el('p', 'saved', `结果存在 ${d.saved}`),
      ]
    : []))
  document.querySelectorAll('.logs ol').forEach((o, i) => {
    if (stick[i] ?? true)
      o.scrollTop = o.scrollHeight
  })
  document.querySelectorAll<HTMLDetailsElement>('.logs details').forEach((o, i) => o.open = open[i] ?? false)
}

function post(path: string, body: object): Promise<Response> {
  return fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  })
}

form.addEventListener('submit', async (e) => {
  e.preventDefault()
  const f = new FormData(form)
  const r = await post('/api/start', {
    ...Object.fromEntries(f),
    arms: f.getAll('arms'),
  })
  $('error').textContent = r.ok
    ? ''
    : (await r.json() as { error: string }).error
  await tick()
})
$('stop').addEventListener('click', () => post('/api/stop', {}))

async function tick(): Promise<void> {
  try {
    draw(await (await fetch('/api/state')).json() as State | null)
  }
  catch {
    $('error').textContent = '本机服务停了，回终端重新运行一次。'
  }
}

info = await (await fetch('/api/info')).json() as Info
field('provider').replaceChildren(...info.providers.map(p => Object.assign(document.createElement('option'), { value: p.id, textContent: p.name })))
$('arms').replaceChildren(...Object.entries(info.arms).map(([id, name]) => {
  const box = Object.assign(document.createElement('input'), {
    type: 'checkbox',
    name: 'arms',
    value: id,
    checked: true,
  })
  return el('label', '', box, name)
}))
field('provider').addEventListener('change', pick)
pick()
if (!info.engine)
  $('error').textContent = '没有找到 flowmap，流程那一边跑不了。先运行 npm install -g @agent-flowmap/cli，再重新打开。'
await tick()
setInterval(tick, 1000)
