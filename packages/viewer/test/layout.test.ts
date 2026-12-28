import type { Data, MapNode } from '../src/data.ts'
import { expect, it } from 'bun:test'
import { layout } from '../src/layout.ts'
import { cells, columns } from '../src/track.ts'

function n(key: string, type: MapNode['type'] = 'script', rejectTo: string[] = []): MapNode {
  return {
    key,
    type,
    name: key,
    level: key.includes('/')
      ? key.slice(0, key.lastIndexOf('/'))
      : '',
    rejectTo,
    cap: 2,
    auto: false,
    conf: {},
  }
}
function e(from: string, to: string) {
  return {
    id: `${from}->${to}`,
    from,
    to,
    label: '',
  }
}
const d: Data = {
  id: 't',
  name: 't',
  stages: {},
  nodes: [
    n('a'),
    n('b'),
    n('c'),
    n('s', 'enter'),
    n('s/x', 'agent'),
    n('s/y', 'agent'),
    n('s/$check', 'check', ['s/x']),
    n('s/$end', 'leave'),
    n('z'),
  ],
  edges: [
    e('a', 'b'),
    e('a', 'c'),
    e('b', 's'),
    e('c', 's'),
    e('a', 'z'),
    e('s', 's/x'),
    e('s', 's/y'),
    e('s/x', 's/$check'),
    e('s/y', 's/$check'),
    e('s/$check', 's/$end'),
    e('s/$end', 'z'),
  ],
}

it('同一层的节点互不重叠，环节里的节点都在外框之内，边只往下走', () => {
  const { boxes, w, h } = layout(d)
  expect(boxes.size).toBe(d.nodes.length - 1)
  const all = [...boxes]
  for (const [k, p] of all) {
    expect(p.x >= 0 && p.y >= 0 && p.x + p.w <= w && p.y + p.h <= h, `${k} 在画布内`).toBe(true)
    const o = p.level && boxes.get(p.level)
    if (o)
      expect(p.x >= o.x && p.y >= o.y + 40 && p.x + p.w <= o.x + o.w && p.y + p.h <= o.y + o.h, `${k} 在 ${p.level} 内`).toBe(true)
    for (const [j, q] of all) {
      if (j > k && q.level === p.level)
        expect(p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y, `${k} 和 ${j} 重叠`).toBe(true)
    }
  }
  for (const x of d.edges) {
    const p = boxes.get(x.from.replace('/$end', ''))
    const q = boxes.get(x.to)
    if (p && q && p.level === q.level)
      expect(q.row > p.row, x.id).toBe(true)
  }
})

it('进度轨按先后分列，并排的在同一列，环节里有几步就有几格', () => {
  expect(columns(d, layout(d).boxes).map(c => c.map(x => x.key))).toEqual([
    ['a'],
    ['b', 'c'],
    ['s'],
    ['z'],
  ])
  const run = {
    nodes: {
      'a': { status: 'ok' },
      's': { status: 'ok' },
      's/x': { status: 'ok' },
      's/y': { status: 'running' },
      's/$end': { status: 'pending' },
    },
  } as unknown as Data['run']
  const of = (k: string) => cells({ ...d, run }, d.nodes.find(x => x.key === k)!)
  expect(of('s')).toEqual(['ok', 'running', 'pending'])
  expect(of('a')).toEqual(['ok'])
})
