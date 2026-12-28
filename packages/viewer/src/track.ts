/** 顶上那条进度轨：整条流程按先后横着排开，环节里有几步就分几格。点一段，图就走到那里。 */
import type { Data, MapNode, Status } from './data.ts'
import type { Box } from './layout.ts'
import { isStep, statusOf } from './data.ts'
import { el } from './panel.ts'
import { STATUS } from './words.ts'

/** 按图上的行分列：同一行的是并排做的，叠在同一列里 */
export function columns(d: Data, boxes: Map<string, Pick<Box, 'row' | 'level'>>): MapNode[][] {
  const out: MapNode[][] = []
  for (const n of d.nodes) {
    const b = boxes.get(n.key)
    if (b?.level === '')
      (out[b.row] ??= []).push(n)
  }
  return out.filter(Boolean)
}

/** 这一段里要画的格子：普通步骤一格，环节里每一步一格，逐项处理的每一项一格 */
export function cells(d: Data, n: MapNode): Status[] {
  const run = d.run!
  if (n.type === 'enter')
    return d.nodes.filter(x => isStep(x) && x.key.startsWith(`${n.key}/`)).map(x => statusOf(run, x))
  const items = Object.values(run.nodes[n.key]?.items ?? {})
  return items.length
    ? items.map(i => i.status)
    : [
        statusOf(run, n),
      ]
}

export function track(host: HTMLElement, d: Data, boxes: Map<string, Box>, sel: string | null, go: (k: string) => void): void {
  host.hidden = !d.run
  if (!d.run)
    return
  const x = host.scrollLeft
  host.replaceChildren(...columns(d, boxes).map((list) => {
    const col = el('div', null, 'col')
    col.style.flexGrow = String(Math.max(...list.map(n => cells(d, n).length)))
    for (const n of list) {
      const s = statusOf(d.run!, n)
      const b = el('button', null, `seg ${s}`)
      if (sel === n.key || sel?.startsWith(`${n.key}/`))
        b.setAttribute('aria-current', 'step')
      b.title = `${n.name}：${STATUS[s]}`
      const bar = el('span', null, 'cells')
      bar.append(...cells(d, n).map(c => el('i', null, c)))
      b.append(bar, el('span', n.name, 'what'))
      b.onclick = () => go(n.key)
      col.append(b)
    }
    return col
  }))
  host.scrollLeft = x
}
