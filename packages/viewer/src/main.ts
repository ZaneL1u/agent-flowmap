import type { Data } from './data.ts'
import type { Drawn } from './draw.ts'

import { isStep } from './data.ts'
import { draw } from './draw.ts'
import { panel } from './panel.ts'
import { track } from './track.ts'
import { STATUS } from './words.ts'
import './style.css'

declare global { interface Window { FLOWMAP: { data: Data, live: boolean } } }

const $ = (id: string): HTMLElement => document.getElementById(id)!
const stage = $('stage')
let { data, live } = window.FLOWMAP
let sel: string | null = null
let drawn: Drawn
const view = { x: 20, y: 20, k: 1 }

const move = (): void => drawn.root.setAttribute('transform', `translate(${view.x},${view.y}) scale(${view.k})`)

function show(): void {
  const steps = data.nodes.filter(isStep)
  const run = data.run
  document.title = `${data.name} · Agent Flowmap`
  $('title').textContent = data.name
  const done = steps.filter(n => ['ok', 'skipped'].includes(run?.nodes[n.key]?.status ?? '')).length
  $('sub').textContent = run
    ? `${data.id} · ${STATUS[run.status]} · ${done}/${steps.length}`
    : `${steps.length} 个步骤`
  drawn = draw(stage, data, sel, pick)
  move()
  panel($('side'), data, sel, pick)
  track($('track'), data, drawn.boxes, sel, (k) => {
    pick(k)
    center(k)
  })
}

/** 把一步移到画面里：比画面高的环节从顶上开始看 */
function center(k: string): void {
  const p = drawn.boxes.get(k)
  if (!p)
    return
  const b = stage.getBoundingClientRect()
  view.x = b.width / 2 - (p.x + p.w / 2) * view.k
  view.y = Math.max(16 - p.y * view.k, b.height / 2 - (p.y + p.h / 2) * view.k)
  move()
}

function pick(k: string | null): void {
  const same = document.activeElement?.closest('[data-key]')?.getAttribute('data-key') === k
  sel = k
  show()
  $('side').scrollTop = 0
  if (same && k)
    stage.querySelector<SVGElement>(`[data-key="${CSS.escape(k)}"]`)?.focus()
}

function fit(whole: boolean): void {
  const b = stage.getBoundingClientRect()
  const wide = (b.width - 40) / drawn.w
  view.k = whole
    ? Math.min(1.2, wide, (b.height - 40) / drawn.h)
    : Math.min(1, wide)
  view.x = (b.width - drawn.w * view.k) / 2
  view.y = whole
    ? Math.max(20, (b.height - drawn.h * view.k) / 2)
    : 16
  const now = !whole && data.nodes.find(n => isStep(n) && ['running', 'waiting', 'failed'].includes(data.run?.nodes[n.key]?.status ?? ''))
  const p = now && drawn.boxes.get(now.key)
  if (p)
    view.y = Math.min(16, b.height / 2 - p.y * view.k)
  move()
}

let grab: { x: number, y: number } | null = null
stage.addEventListener('pointerdown', (e) => {
  if ((e.target as Element).closest('[data-key]:not(.group)'))
    return
  grab = { x: e.clientX - view.x, y: e.clientY - view.y }
})
window.addEventListener('pointermove', (e) => {
  if (!grab)
    return
  stage.className = 'drag'
  view.x = e.clientX - grab.x
  view.y = e.clientY - grab.y
  move()
})
for (const t of ['pointerup', 'pointercancel']) {
  window.addEventListener(t, () => {
    grab = null
    setTimeout(() => (stage.className = ''))
  })
}
// 拖动画布后松手不算点了环节
stage.addEventListener('click', (e) => {
  if (stage.className === 'drag')
    e.stopPropagation()
}, true)
stage.addEventListener('wheel', (e) => {
  e.preventDefault()
  if (e.ctrlKey || e.metaKey) {
    const b = stage.getBoundingClientRect()
    const x = e.clientX - b.left
    const y = e.clientY - b.top
    const k = Math.min(2.5, Math.max(0.12, view.k * Math.exp(-e.deltaY * 0.01)))
    view.x = x - ((x - view.x) * k) / view.k
    view.y = y - ((y - view.y) * k) / view.k
    view.k = k
  }
  else {
    view.x -= e.deltaX
    view.y -= e.deltaY
  }
  move()
}, { passive: false })
$('fit').onclick = () => fit(true)
$('one').onclick = () => {
  Object.assign(view, { x: 20, y: 16, k: 1 })
  move()
}

show()
fit(false)
document.querySelector('#track .running, #track .waiting, #track .failed')?.scrollIntoView({ inline: 'center', block: 'nearest' })
if (live) {
  setInterval(async () => {
    try {
      const next = (await (await fetch('data.json')).json()) as Data
      if (JSON.stringify(next) === JSON.stringify(data))
        return
      data = next
      const y = $('side').scrollTop
      show()
      $('side').scrollTop = y
    }
    catch { /* 服务停了就保持最后的画面 */ }
  }, 1500)
}
