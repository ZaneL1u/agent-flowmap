<script setup lang="ts">
/** 对照清单：技能里的每一句话，落到了流程的哪一步、哪条标准。原文直接读 examples 里的文件。 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import skill from '../../../examples/release-notes/SKILL.md?raw'

type Who = 'script' | 'agent' | 'check' | 'review' | 'human'
interface Item { id: string, who: Who, text: string }
interface Step extends Item { name: string, accept: Item[] }

const WHO: Record<Who, string> = {
  script: '脚本',
  agent: 'Agent 做',
  check: '引擎验',
  review: '另一个 Agent 验',
  human: '你定',
}

const STEPS: Step[] = [
  {
    id: 'collect',
    name: '取提交',
    who: 'script',
    text: '有固定做法，不经过模型',
    accept: [],
  },
  {
    id: 'sort',
    name: '归类',
    who: 'agent',
    text: '只读，交一份清单',
    accept: [
      { id: 'all', who: 'check', text: '每个提交都归了类，一个不漏，也没有多出来的' },
    ],
  },
  {
    id: 'skipped',
    name: '复核不写的',
    who: 'review',
    text: '只看归在「不写」的，不成立就退回归类',
    accept: [],
  },
  {
    id: 'write',
    name: '写说明',
    who: 'agent',
    text: '只许改 RELEASE_NOTES.md',
    accept: [
      { id: 'refs', who: 'check', text: '该写的提交都写了，每条都带真实的提交号' },
      { id: 'migrate', who: 'check', text: '每条不兼容的改动，下面都写了怎么迁移' },
      { id: 'match', who: 'review', text: '每一条说的变化，都和那个提交实际改的一致' },
      { id: 'plain', who: 'review', text: '没读过代码的用户看得懂每一条，没有照抄提交信息' },
      { id: 'ok', who: 'human', text: '可以照这份说明打 tag' },
    ],
  },
  {
    id: 'tag',
    name: '打 tag',
    who: 'script',
    text: '你同意了才会走到这里',
    accept: [],
  },
]
/** 技能里的第几句 → 落到哪里 */
const TO = [
  'collect',
  'sort',
  'all',
  'plain',
  'migrate',
  'refs',
  'match',
  'ok',
]

const items = new Map(STEPS.flatMap(s => [s, ...s.accept]).map(x => [x.id, x]))
const lines = skill.split('\n').filter(l => l.startsWith('- ')).map((l, i) => ({
  text: l.slice(2),
  to: TO[i]!,
}))
const who = (id: string): Who => items.get(id)!.who

/** 落在步骤上就说步骤的名字，落在标准上就说那条标准 */
function place(id: string): string {
  const step = STEPS.find(s => s.id === id)
  return step
    ? `「${step.name}」这一步`
    : items.get(id)!.text
}

const root = ref<HTMLElement>()
const sel = ref<string | null>(null)
const curves = ref<{ to: string, d: string }[]>([])
const linked = computed(() => new Set(TO))

function draw(): void {
  const el = root.value!
  const o = el.getBoundingClientRect()
  const at = (s: string): DOMRect => el.querySelector(s)!.getBoundingClientRect()
  curves.value = lines.map((l) => {
    const a = at(`[data-from="${l.to}"]`)
    const b = at(`[data-to="${l.to}"] .pin`)
    const x1 = a.right - o.left
    const y1 = a.top + a.height / 2 - o.top
    const x2 = b.left - o.left - 2
    const y2 = b.top + b.height / 2 - o.top
    const m = (x2 - x1) * 0.5
    return { to: l.to, d: `M${x1} ${y1}C${x1 + m} ${y1} ${x2 - m} ${y2} ${x2} ${y2}` }
  })
}

let watch: ResizeObserver | undefined
onMounted(() => {
  watch = new ResizeObserver(draw)
  watch.observe(root.value!)
})
onBeforeUnmount(() => watch?.disconnect())
</script>

<template>
  <div ref="root" class="pair" :class="{ picked: sel }" @mouseleave="sel = null">
    <svg class="wires" aria-hidden="true"><path v-for="c in curves" :key="c.to" :d="c.d" :class="[who(c.to), { on: sel === c.to }]" /></svg>

    <div class="skill">
      <h3>原来：release-notes 技能</h3>
      <ul>
        <li v-for="l in lines" :key="l.to">
          <button type="button" :data-from="l.to" :class="[who(l.to), { on: sel === l.to }]" @mouseenter="sel = l.to" @focus="sel = l.to" @click="sel = l.to">
            {{ l.text }}
            <small>落到：{{ place(l.to) }}</small>
          </button>
        </li>
      </ul>
    </div>

    <div class="flow">
      <h3>现在：release-notes.yaml</h3>
      <ol>
        <li v-for="s in STEPS" :key="s.id" :class="s.who">
          <div class="step" :data-to="s.id" :class="{ on: sel === s.id }" @mouseenter="linked.has(s.id) && (sel = s.id)">
            <i class="pin" /><b>{{ s.name }}</b><em>{{ WHO[s.who] }}</em><span>{{ s.text }}</span>
          </div>
          <ul v-if="s.accept.length">
            <li v-for="a in s.accept" :key="a.id" :data-to="a.id" :class="[a.who, { on: sel === a.id }]" @mouseenter="linked.has(a.id) && (sel = a.id)">
              <i class="pin" /><span>{{ a.text }}</span><em>{{ WHO[a.who] }}</em>
            </li>
          </ul>
        </li>
      </ol>
    </div>
  </div>
</template>

<style scoped>
.pair { position: relative; display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 7fr); gap: 32px 132px }
.pair ul, .pair ol { margin: 0; padding: 0; list-style: none }
h3 { margin: 0 0 16px; color: var(--ink-2); font-size: 15px; font-weight: 600; line-height: 1.5 }
.script { --c: var(--script-ink) } .agent { --c: var(--agent-ink) } .check { --c: var(--green-ink) } .review { --c: var(--agent-ink) } .human { --c: var(--human-ink) }

.wires { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; pointer-events: none }
.wires path { fill: none; stroke: var(--c); stroke-width: 2; opacity: .5; transition: opacity .2s, stroke-width .2s }
.picked .wires path { opacity: .14 }
.picked .wires path.on { opacity: 1; stroke-width: 3.5 }

.skill li + li { margin-top: 10px }
.skill button { display: block; width: 100%; min-height: 58px; padding: 14px 18px; border-radius: 10px; background: var(--paper); color: var(--ink); font-size: 16px; line-height: 1.65; text-align: left; transition: background-color .2s, color .2s }
.skill button.on { background: var(--c); color: var(--paper) }
.skill small { display: none }

.flow li.script, .flow li.agent, .flow li { position: relative }
.flow ol > li { padding: 0 0 22px 34px }
/* 主线：从第一步连到最后一步 */
.flow ol > li:not(:last-child)::before { content: ""; position: absolute; left: 8px; top: 16px; bottom: -14px; width: 4px; background: var(--rail) }
.step { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 12px; padding: 2px 0; line-height: 1.65 }
.step b { font-size: 20px; font-weight: 600 }
.step span { color: var(--ink-2); font-size: 15px }
.pin { position: absolute; border-radius: 50%; background: var(--wash); border: 4px solid var(--c); transition: background-color .2s }
.step .pin { left: 0; top: 9px; width: 20px; height: 20px }
em { flex: none; color: var(--c); font-size: 14px; font-style: normal; font-weight: 600 }
.flow ul { margin-top: 6px }
.flow ul li { display: flex; justify-content: space-between; gap: 16px; align-items: baseline; padding: 7px 0 7px 24px; border-bottom: 1px solid var(--rule); line-height: 1.6 }
.flow ul li:last-child { border: 0 }
.flow ul .pin { left: 2px; top: 15px; width: 10px; height: 10px; border-width: 3px }
.on > .pin { background: var(--c) }
.flow ul li.on span, .step.on b { color: var(--c) }

@media (max-width: 1080px) {
  .pair { grid-template-columns: minmax(0, 1fr); gap: 40px }
  .wires { display: none }
  .skill small { display: block; color: var(--c); font-size: 14px }
  .skill button.on small { color: inherit }
}
@media (max-width: 640px) {
  .flow ul li { flex-direction: column; gap: 0 }
  .skill button { padding: 12px 16px }
}
</style>
