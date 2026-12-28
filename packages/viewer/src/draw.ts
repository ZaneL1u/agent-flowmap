import type { Data, MapNode } from './data.ts'
import type { Box } from './layout.ts'
import { isStep, tally } from './data.ts'
import { H, layout, outer, W } from './layout.ts'
import { cut, KIND, STATUS } from './words.ts'

const NS = 'http://www.w3.org/2000/svg'
type Attrs = Record<string, string | number>
function svg(tag: string, a: Attrs, parent?: Element, text?: string): SVGElement {
  const e = document.createElementNS(NS, tag)
  for (const k in a) e.setAttribute(k, String(a[k]))
  if (text != null)
    e.textContent = text
  parent?.append(e)
  return e
}

export interface Drawn { root: SVGElement, boxes: Map<string, Box>, w: number, h: number }

export function draw(host: HTMLElement, d: Data, sel: string | null, pick: (k: string) => void): Drawn {
  const { boxes, w, h } = layout(d)
  const top = svg('svg', {
    'width': '100%',
    'height': '100%',
    'role': 'group',
    'aria-label': d.name,
  })
  const defs = svg('defs', {}, top)
  for (const m of ['line', 'ok', 'back']) {
    const e = svg('marker', {
      id: `m-${m}`,
      viewBox: '0 0 8 8',
      refX: 7,
      refY: 4,
      markerWidth: 7,
      markerHeight: 7,
      orient: 'auto',
    }, defs)
    svg('path', { d: 'M0 0L8 4L0 8z', class: `m-${m}` }, e)
  }
  const root = svg('g', {}, top)
  const [groups, lines, nodes, labels] = [0, 0, 0, 0].map(() => svg('g', {}, root)) as [SVGElement, SVGElement, SVGElement, SVGElement]
  const by = new Map(d.nodes.map(n => [n.key, n]))

  const button = (cls: string, k: string, label: string, parent: Element, at: Attrs = {}): SVGElement => {
    const g = svg('g', {
      'class': sel === k
        ? `${cls} sel`
        : cls,
      'tabindex': 0,
      'role': 'button',
      'aria-label': label,
      'data-key': k,
      ...at,
    }, parent)
    g.addEventListener('click', () => pick(k))
    g.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' && e.key !== ' ')
        return
      e.preventDefault()
      pick(k)
    })
    return g
  }

  for (const n of d.nodes) {
    const p = boxes.get(n.key)
    if (!p)
      continue
    if (n.type === 'enter') {
      const s = d.stages[n.key]
      const g = button('group', n.key, `环节 ${n.name}`, groups)
      svg('rect', {
        x: p.x,
        y: p.y,
        width: p.w,
        height: p.h,
        rx: 8,
      }, g)
      const room = Math.floor((p.w - 24) / 12)
      svg('text', { x: p.x + 12, y: p.y + 19, class: 'name' }, g, cut(n.name, room))
      const list = d.nodes.filter(x => x.level === n.key && x.auto).flatMap(x => (x.conf.accept ?? []).map(c => ({ node: x.key, c })))
      const t = tally(d, list)
      const count = t.all
        ? (d.run
            ? `验收 ${t.met}/${t.all}`
            : `${t.all} 条验收标准`)
        : '没有环节标准'
      svg('text', { x: p.x + 12, y: p.y + 35, class: 'meta' }, g, cut(s?.goal
        ? `${count} · ${s.goal}`
        : count, room))
    }
    else {
      node(n, p)
    }
  }

  function node(n: MapNode, p: Box): void {
    const s = d.run?.nodes[n.key]
    const status = s?.status ?? 'pending'
    const g = button(`node t-${n.type} ${status}${n.auto ? ' auto' : ''}`, n.key, `${n.name}，${KIND[n.type]}${d.run
      ? `，${STATUS[status]}`
      : ''}`, nodes, { transform: `translate(${p.x},${p.y})` })
    svg('rect', {
      class: 'box',
      width: W,
      height: H,
      rx: 6,
    }, g)
    svg('rect', {
      class: 'kind',
      width: 5,
      height: H - 12,
      x: 7,
      y: 6,
      rx: 2,
    }, g)
    svg('text', {
      'x': 20,
      'y': 20,
      'font-size': 13,
      'font-weight': 600,
    }, g, cut(n.name, 11))
    const meta: string[] = [KIND[n.type]]
    const items = s?.items && Object.values(s.items)
    if (items)
      meta.push(`${items.filter(i => i.status === 'ok').length}/${items.length} 项`)
    else if (n.conf.forEach)
      meta.push('逐项')
    const t = tally(d, (n.conf.accept ?? []).map(c => ({ node: n.key, c })))
    if (t.all) {
      meta.push(d.run
        ? `验收 ${t.met}/${t.all}`
        : `${t.all} 条标准`)
    }
    if (s?.reworks)
      meta.push(`返工 ${s.reworks}`)
    svg('text', { x: 20, y: 37, class: 'meta' }, g, meta.join(' · '))
    if (status !== 'pending') {
      svg('circle', {
        class: `dot s-${status}`,
        cx: W - 14,
        cy: 14,
        r: 5,
      }, g)
    }
    svg('title', {}, g, n.name)
  }

  const lane = new Map<string, number>()
  for (const e of d.edges) {
    const enters = by.get(e.from)?.type === 'enter' && e.to.startsWith(`${e.from}/`)
    const leaves = e.to.endsWith('/$end')
    if (enters || leaves)
      continue // 环节的进出由外框表示
    const p = boxes.get(outer(e.from))
    const q = boxes.get(e.to)
    if (!p || !q)
      continue
    const state = d.run?.edges[e.id]
    let path: string, lx: number, ly: number
    if (q.row - p.row > 1) {
      const i = (lane.get(p.level) ?? 0) + 1
      lane.set(p.level, i)
      const x = p.right + 10 + i * 9
      const y1 = p.y + p.h / 2
      const y2 = q.y + q.h / 2
      path = `M${p.x + p.w} ${y1}H${x - 8}Q${x} ${y1} ${x} ${y1 + 8}V${y2 - 8}Q${x} ${y2} ${x - 8} ${y2}H${q.x + q.w + 2}`
      lx = p.x + p.w + 8
      ly = y1 - 5
    }
    else {
      const x1 = p.x + p.w / 2
      const y1 = p.y + p.h
      const x2 = q.x + q.w / 2
      const m = (y1 + q.y) / 2
      path = `M${x1} ${y1}C${x1} ${m} ${x2} ${m} ${x2} ${q.y - 1}`
      lx = (x1 + x2) / 2 + 6
      ly = m + 4
    }
    const taken = state === true
    const cls = taken
      ? 'edge yes'
      : state === false
        ? 'edge no'
        : 'edge'
    svg('path', { 'class': cls, 'd': path, 'marker-end': `url(#m-${taken ? 'ok' : 'line'})` }, lines)
    if (e.label)
      svg('text', { x: lx, y: ly, class: 'lbl' }, labels, cut(e.label, 18))
  }

  let i = 0
  for (const n of d.nodes.filter(isStep)) {
    for (const t of n.rejectTo) {
      const p = boxes.get(n.key)
      const q = boxes.get(t)
      if (!p || !q)
        continue
      const x = Math.min(p.x, q.x) - 12 - (i++ % 6) * 8
      const y1 = p.y + p.h / 2 + 8
      const y2 = q.y + q.h / 2 + 8
      const r = y1 > y2
        ? 8
        : -8
      const path = `M${p.x} ${y1}H${x + 8}Q${x} ${y1} ${x} ${y1 - r}V${y2 + r}Q${x} ${y2} ${x + 8} ${y2}H${q.x - 2}`
      const b = svg('path', { 'class': 'back', 'd': path, 'marker-end': 'url(#m-back)' }, lines)
      svg('title', {}, b, `${n.name} 打回 ${by.get(t)?.name}，最多 ${by.get(t)?.cap} 次`)
    }
  }
  host.replaceChildren(top)
  return { root, boxes, w, h }
}
