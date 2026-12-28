import type { Criterion, Data } from './data.ts'
import { isStep, proofs, stageGate, statusOf } from './data.ts'
import { BY, cut, EVENT, KIND, STATUS } from './words.ts'

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string | null, cls?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag)
  if (text != null)
    e.textContent = text
  if (cls)
    e.className = cls
  return e
}

export function panel(s: HTMLElement, d: Data, sel: string | null, pick: (k: string | null) => void): void {
  s.replaceChildren()
  const by = new Map(d.nodes.map(n => [n.key, n]))
  const name = (k: string): string => by.get(k)?.name ?? k
  const run = d.run

  const block = (title: string, v: unknown): void => {
    if (v == null || v === '' || (Array.isArray(v) && !v.length))
      return
    s.append(el('h3', title), el('pre', typeof v === 'string'
      ? v
      : JSON.stringify(v, null, 1)))
  }
  const criteria = (title: string, list: Criterion[], node: (c: Criterion) => string | undefined): void => {
    if (!list.length)
      return
    s.append(el('h3', title))
    for (const c of list) {
      const got = proofs(run, node(c) ?? '', c.id)
      const met = got.length > 0 && got.every(p => p.ok)
      const row = el('div', null, 'crit')
      const mark = el('span', met
        ? '✓'
        : got.length ? '✗' : '·', got.length
        ? (met ? 'yes' : 'no')
        : 'mark')
      mark.setAttribute('aria-label', met
        ? '达到'
        : got.length ? '没达到' : '还没验')
      const body = el('div', c.text)
      body.append(el('small', `${BY[c.by]}${c.run
        ? `：${c.run}`
        : ''}${c.fix
        ? ` · 没达到就回到「${name(c.fix)}」`
        : ''}`))
      for (const p of got) {
        if (p.evidence)
          body.append(el('small', `证据${p.item}：${p.evidence}`))
      }
      row.append(mark, body)
      s.append(row)
    }
  }
  const back = (): void => {
    const b = el('button', '← 返回')
    b.onclick = () => pick(null)
    const p = el('p')
    p.append(b)
    s.append(p)
  }

  if (sel === null) {
    s.append(el('h2', d.name))
    if (d.desc)
      s.append(el('p', d.desc))
    for (const [code, w] of Object.entries(run?.waits ?? {})) {
      const b = el('div', null, 'wait')
      b.append(el('b', `${name(w.node)} 等人决定 [${code}]`), el('p', w.reason))
      s.append(b)
    }
    const whole = d.stages['']
    if (whole?.goal)
      s.append(el('h3', '目标'), el('p', whole.goal, 'goal'))
    criteria('整条流程的验收标准', whole?.accept ?? [], c => stageGate(d, '', c.id))
    const stages = Object.entries(d.stages).filter(([k]) => k)
    if (stages.length)
      s.append(el('h3', '环节'))
    for (const [k, g] of stages) {
      const row = el('div', null, 'ev')
      const b = el('button', g.name, 'link')
      b.onclick = () => pick(k)
      row.append(b, el('div', g.goal || (g.accept.length
        ? `${g.accept.length} 条验收标准`
        : '没有写目标和标准'), 'sub'))
      s.append(row)
    }
    if (!run)
      return
    s.append(el('h3', '最近发生的事'))
    for (const e of run.events.filter(x => EVENT[x.event]).slice(-60).reverse()) {
      const row = el('div', null, 'ev')
      const who = e.node ?? String(e.task ?? '').replace(/#\d+$/, '').replace(/\[.*$/, '')
      row.append(el('time', String(e.at).slice(11, 19)), `${who
        ? name(who)
        : ''} ${EVENT[e.event]}`)
      const text = e.summary || e.error || e.text || (e.problems ?? []).join('；') || (e.issues ?? []).map((i: { title: string }) => i.title).join('；') || e.reason
      if (text)
        row.append(el('div', cut(String(text), 200)))
      s.append(row)
    }
    return
  }

  const n = by.get(sel)
  if (!n)
    return
  const c = n.conf
  const st = run?.nodes[sel]
  back()
  const about = [
    KIND[n.type],
    n.key,
    ...(run
      ? [STATUS[statusOf(run, n)]]
      : []),
  ]
  s.append(el('h2', n.name), el('p', about.join(' · '), 'sub'))
  if (!isStep(n)) {
    const g = d.stages[n.key]
    if (g?.goal)
      s.append(el('h3', '目标'), el('p', g.goal, 'goal'))
    criteria('验收标准', g?.accept ?? [], x => stageGate(d, n.key, x.id))
    return
  }
  if (c.desc)
    s.append(el('p', c.desc))
  criteria('验收标准', c.accept ?? [], () => n.key)
  if (st) {
    block('结论', st.summary)
    block('错误', st.error)
    block('被打回的原因', (st.feedback?.issues ?? []).map(i => `- ${i.title}${i.detail
      ? `：${i.detail}`
      : ''}`).join('\n'))
    block('各项', Object.entries(st.items ?? {}).map(([k, v]) => `${STATUS[v.status]}  ${k}${v.summary
      ? `  ${v.summary}`
      : ''}`).join('\n'))
    block('这一步留下的产物', Object.entries(run!.artifacts).filter(([, a]) => a.node === sel).map(([k, a]) => `${k}：${a.path}`).join('\n'))
  }
  block('要做的事', c.prompt)
  block('要人决定什么', c.ask)
  block('脚本', c.run)
  block('请求', c.request)
  block('必须产出', (c.outputs ?? []).map((o: any) => `${o.path}${o.required === false
    ? '（可选）'
    : ''}${o.schema ? '（校验 schema）' : ''}${o.desc
    ? `  ${o.desc}`
    : ''}`).join('\n'))
  block('能改的路径', c.readOnly
    ? '只读，不能改文件'
    : (c.writes ?? []).join('\n'))
  block('没过时打回', n.rejectTo.map(t => `${name(t)}（最多 ${by.get(t)?.cap} 次）`).join('\n'))
  block('逐项处理', c.forEach)
  block('还没接上的能力', c.unbound)
  block('角色', c.role)
}
