<script setup lang="ts">
/** 技能和流程对着跑的真实结果，直接读 playground/compare/results/ 里的记录。 */
import { computed, ref } from 'vue'

interface Check { id: string, said: string, ok: boolean, bad: string[] }
interface Side { arm: 'short' | 'full' | 'flow', state: string, seconds: number, input?: number, output?: number, checks: Check[] }
interface Result { model: string, sides: Side[] }

const files = import.meta.glob<Result>('../../../playground/compare/results/*.json', { eager: true, import: 'default' })
const NAMES: Record<string, string> = {
  'claude-haiku-5-5': 'Claude Haiku 5.5',
  'gpt-5.6-luna:low': 'GPT-5.6 Luna（推理强度 low）',
  'opencode/nemotron-3.5-lightning-free': 'Nemotron 3.5 Lightning',
}
const ARMS = [
  { id: 'short', name: '原来的技能', what: '八句话' },
  { id: 'full', name: '写详细的技能', what: '和流程同样的要求，写成一份技能' },
  { id: 'flow', name: '流程', what: '每一步起一个新的 Agent，过不了检查就退回' },
] as const

const models = computed(() => {
  const by = new Map<string, Result[]>()
  for (const r of Object.values(files)) {
    by.set(r.model, [
      ...by.get(r.model) ?? [],
      r,
    ])
  }
  const order = Object.keys(NAMES)
  return [...by].sort(([a], [b]) => (order.indexOf(a) + 99) % 99 - (order.indexOf(b) + 99) % 99)
})
const picked = ref(models.value[0]?.[0])
const runs = computed(() => models.value.find(([m]) => m === picked.value)?.[1] ?? [])

const cols = computed(() => ARMS.map((arm) => {
  const sides = runs.value.flatMap(r => r.sides.filter(s => s.arm === arm.id))
  const mean = (f: (s: Side) => number): number => sides.reduce((n, s) => n + f(s), 0) / sides.length
  const tokens = sides.every(s => s.input)
    ? mean(s => s.input! + s.output!)
    : 0
  return {
    ...arm,
    n: sides.length,
    time: mean(s => s.seconds),
    tokens,
    cells: (sides[0]?.checks ?? []).map((c, i) => {
      const bad = sides.flatMap(s => s.checks[i]!.bad.map(tidy))
      return {
        good: sides.filter(s => s.checks[i]!.ok).length,
        bad: [
          ...new Set(bad),
        ],
      }
    }),
  }
}).filter(c => c.n))
const said = computed(() => runs.value[0]?.sides[0]?.checks.map(c => c.said) ?? [])

/** 提交号对读者没有用，留下提交信息就够了 */
function tidy(s: string): string {
  return s.replaceAll(/\b[0-9a-f]{7}(?=「)/g, '').replaceAll(/\s+(?=「)/g, '')
}
function tally(good: number, n: number): string {
  if (n === 1)
    return good ? '做到了' : '没做到'
  if (good === n)
    return `${n} 次都做到`
  return good
    ? `${n} 次里 ${n - good} 次没做到`
    : `${n} 次都没做到`
}
function clock(s: number): string {
  return s < 60
    ? `${Math.round(s)} 秒`
    : `${Math.floor(s / 60)} 分 ${Math.round(s % 60)} 秒`
}
</script>

<template>
  <div class="versus">
    <div v-if="models.length > 1" class="models" role="group" aria-label="换一个模型">
      <button v-for="[m] in models" :key="m" type="button" :aria-pressed="m === picked" @click="picked = m">
        {{ NAMES[m] ?? m }}
      </button>
    </div>
    <div class="scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">
              技能里的话
            </th>
            <th v-for="c in cols" :key="c.id" scope="col">
              <b>{{ c.name }}</b>{{ c.what }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(s, i) in said" :key="s">
            <th scope="row">
              {{ s }}
            </th>
            <td v-for="c in cols" :key="c.id" :data-arm="c.name" :class="{ bad: c.cells[i]!.good < c.n }">
              <b>{{ tally(c.cells[i]!.good, c.n) }}</b>
              <details v-if="c.cells[i]!.bad.length">
                <summary>哪里没做到</summary>
                <ul>
                  <li v-for="b in c.cells[i]!.bad" :key="b">
                    {{ b }}
                  </li>
                </ul>
              </details>
            </td>
          </tr>
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">
              平均花了
            </th>
            <td v-for="c in cols" :key="c.id" :data-arm="c.name">
              {{ clock(c.time) }}<template v-if="c.tokens">
                ，{{ (c.tokens / 10000).toFixed(0) }} 万 token
              </template>
            </td>
          </tr>
        </tfoot>
      </table>
    </div>
  </div>
</template>

<style scoped>
.versus { container-type: inline-size; --ok: #14693a; --off: #a84a08; --line: #cbdfd2; --soft: #4a6154; --main: #12241a; --pick: #14733f }
.dark .versus { --ok: #6fd39b; --off: #f2a86e; --line: #2c3f34; --soft: #a3b8ab; --main: #e6efe9; --pick: #1f7f49 }
.models { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 24px }
.models button { min-height: 40px; padding: 6px 16px; border: 1px solid var(--line); border-radius: 8px; color: var(--main); font-size: 15px }
.models button:hover { border-color: var(--pick) }
.models button[aria-pressed=true] { border-color: var(--pick); background: var(--pick); color: #fff }
.scroll table { display: table; width: 100%; margin: 0; border-collapse: collapse; table-layout: fixed; text-align: left; line-height: 1.65; font-variant-numeric: tabular-nums }
.scroll tr { border: 0; background: none }
.scroll :is(th, td) { padding: 16px 24px 16px 0; border: 0; border-top: 1px solid var(--line); background: none; vertical-align: top; color: var(--main); font-size: 16px; font-weight: 400; text-align: left }
.scroll thead th { padding-top: 0; border: 0; color: var(--soft); font-size: 14px }
.scroll thead b { display: block; color: var(--main); font-size: 18px; font-weight: 600 }
.scroll tbody th { font-weight: 500 }
.scroll td > b { color: var(--ok); font-weight: 600 }
.scroll .bad > b { color: var(--off) }
.scroll tfoot :is(th, td) { color: var(--soft); font-size: 15px }
.scroll details { margin: 4px 0 0; color: var(--soft); font-size: 14px }
.scroll summary { margin: 0; width: fit-content; cursor: pointer; text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 4px }
.scroll summary:hover { color: var(--main) }
.scroll details ul { margin: 6px 0 0; padding-left: 18px; list-style: disc }
.scroll details li { margin: 2px 0; overflow-wrap: anywhere }

/* 放不下四列时，一句话一段，三边竖着排 */
@container (max-width: 640px) {
  .scroll thead { display: none }
  .scroll tr { display: block; padding: 16px 0; border-top: 1px solid var(--line) }
  .scroll tr :is(th, td) { display: block; padding: 0; border: 0 }
  .scroll tr th { margin-bottom: 6px; font-weight: 600 }
  .scroll tr td { display: grid; grid-template-columns: 8em minmax(0, 1fr); padding: 3px 0 }
  .scroll td::before { content: attr(data-arm); color: var(--soft) }
  .scroll td details { grid-column: 2 }
}
</style>
