import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { Data, MapNode } from '../src/data.ts'
import { layout } from '../src/layout.ts'

const n = (key: string, type: MapNode['type'] = 'script', rejectTo: string[] = []): MapNode => ({
  key, type, name: key, level: key.includes('/') ? key.slice(0, key.lastIndexOf('/')) : '', rejectTo, cap: 2, auto: false, conf: {},
})
const e = (from: string, to: string) => ({ id: `${from}->${to}`, from, to, label: '' })
const d: Data = {
  id: 't', name: 't', stages: {},
  nodes: [n('a'), n('b'), n('c'), n('s', 'enter'), n('s/x', 'agent'), n('s/y', 'agent'), n('s/$check', 'check', ['s/x']), n('s/$end', 'leave'), n('z')],
  edges: [e('a', 'b'), e('a', 'c'), e('b', 's'), e('c', 's'), e('a', 'z'), e('s', 's/x'), e('s', 's/y'), e('s/x', 's/$check'), e('s/y', 's/$check'), e('s/$check', 's/$end'), e('s/$end', 'z')],
}

test('同一层的节点互不重叠，环节里的节点都在外框之内，边只往下走', () => {
  const { boxes, w, h } = layout(d)
  assert.equal(boxes.size, d.nodes.length - 1)
  const all = [...boxes]
  for (const [k, p] of all) {
    assert.ok(p.x >= 0 && p.y >= 0 && p.x + p.w <= w && p.y + p.h <= h, `${k} 在画布内`)
    const o = p.level && boxes.get(p.level)
    if (o) assert.ok(p.x >= o.x && p.y >= o.y + 40 && p.x + p.w <= o.x + o.w && p.y + p.h <= o.y + o.h, `${k} 在 ${p.level} 内`)
    for (const [j, q] of all) if (j > k && q.level === p.level) assert.ok(p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y, `${k} 和 ${j} 重叠`)
  }
  for (const x of d.edges) {
    const p = boxes.get(x.from.replace('/$end', '')), q = boxes.get(x.to)
    if (p && q && p.level === q.level) assert.ok(q.row > p.row, x.id)
  }
})
