/** 布局：每一层单独分行（最长路径定行、重心法排序），环节先排好里面，再当成一个大节点放进上一层。 */
import type { Data } from './data.ts'

export const W = 190
export const H = 46
const GX = 34
const GY = 44
const PAD = 18

export interface Box { x: number, y: number, w: number, h: number, row: number, level: string, right: number }
interface Level {
  w: number
  h: number
  rel: Map<string, { x: number, y: number }>
  row: Map<string, number>
  box: Map<string, { w: number, h: number }>
  left: number
  head: number
  right: number
}

export function outer(k: string): string {
  return k.endsWith('/$end')
    ? k.slice(0, -5)
    : k
}

export function layout(d: Data): { boxes: Map<string, Box>, w: number, h: number } {
  const levels = new Map<string, Level>()

  function arrange(level: string): Level {
    const kids = d.nodes.filter(n => n.level === level && n.type !== 'leave')
    const box = new Map(kids.map(n => [
      n.key,
      n.type === 'enter'
        ? arrange(n.key)
        : { w: W, h: H },
    ]))
    const edges = d.edges.map(e => [
      outer(e.from),
      outer(e.to),
    ] as const).filter(([a, b]) => a !== b && box.has(a) && box.has(b))
    const ins = new Map<string, string[]>(kids.map(n => [n.key, []]))
    for (const [a, b] of edges) ins.get(b)!.push(a)

    const row = new Map<string, number>()
    const depth = (k: string): number => {
      if (!row.has(k))
        row.set(k, Math.max(-1, ...ins.get(k)!.map(depth)) + 1)
      return row.get(k)!
    }
    const rows: string[][] = []
    for (const n of kids) (rows[depth(n.key)] ??= []).push(n.key)
    const at = new Map<string, number>()
    const settle = (r: string[]): void => r.forEach((k, i) => at.set(k, i - (r.length - 1) / 2))
    rows.forEach(settle)
    for (let t = 0; t < 4; t++) {
      for (const r of rows) {
        const want = new Map(r.map((k) => {
          const p = ins.get(k)!.map(x => at.get(x)!)
          return [
            k,
            p.length
              ? p.reduce((a, b) => a + b, 0) / p.length
              : at.get(k)!,
          ]
        }))
        r.sort((a, b) => want.get(a)! - want.get(b)!)
        settle(r)
      }
    }

    const widths = rows.map(r => r.reduce((s, k) => s + box.get(k)!.w, 0) + GX * (r.length - 1))
    const inner = Math.max(W, ...widths)
    const rel = new Map<string, { x: number, y: number }>()
    let y = 0
    rows.forEach((r, i) => {
      let x = (inner - widths[i]!) / 2
      const h = Math.max(...r.map(k => box.get(k)!.h))
      for (const k of r) {
        const b = box.get(k)!
        rel.set(k, { x, y: y + (h - b.h) / 2 })
        x += b.w + GX
      }
      y += h + GY
    })
    // 跨行的边会从中间节点上穿过去，给它们在右边留通道；打回线走左边
    const lanes = edges.filter(([a, b]) => row.get(b)! - row.get(a)! > 1).length
    const backs = kids.reduce((s, n) => s + n.rejectTo.filter(t => box.has(t)).length, 0)
    const left = PAD + (backs
      ? 16 + Math.min(backs, 6) * 8
      : 0)
    const right = PAD + (lanes
      ? 22 + lanes * 9
      : 0)
    const head = level ? 40 : 0
    const l: Level = {
      w: left + inner + right,
      h: Math.max(0, y - GY) + PAD * 2 + head,
      rel,
      row,
      box,
      left,
      head,
      right: left + inner,
    }
    levels.set(level, l)
    return l
  }

  const boxes = new Map<string, Box>()
  function place(level: string, x: number, y: number): void {
    const l = levels.get(level)!
    for (const [k, r] of l.rel) {
      const b = l.box.get(k)!
      const p = {
        x: x + l.left + r.x,
        y: y + PAD + l.head + r.y,
        w: b.w,
        h: b.h,
        row: l.row.get(k)!,
        level,
        right: x + l.right,
      }
      boxes.set(k, p)
      if (levels.has(k))
        place(k, p.x, p.y)
    }
  }
  const top = arrange('')
  place('', 0, 0)
  return { boxes, w: top.w, h: top.h }
}
