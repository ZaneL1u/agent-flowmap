<script setup lang="ts">
/** 首屏的路线：下面那条「写发布说明」，省掉了中间的「复核不写的」。走一遍，在检查处被退回一次，最后停在等人的地方。只演一次。 */
import { onBeforeUnmount, onMounted, ref } from 'vue'

const STOPS = [
  {
    name: '取提交',
    who: '脚本',
    type: 'script',
    x: 100,
    y: 128,
  },
  {
    name: '归类',
    who: 'Agent',
    type: 'agent',
    x: 100,
    y: 226,
  },
  {
    name: '写说明',
    who: 'Agent',
    type: 'agent',
    x: 184,
    y: 368,
  },
  {
    name: '检查',
    who: '引擎跑命令',
    type: 'check',
    x: 184,
    y: 466,
  },
  {
    name: '独立评审',
    who: '另一个 Agent',
    type: 'agent',
    x: 184,
    y: 564,
  },
  {
    name: '你过目',
    who: '等你点头',
    type: 'human',
    x: 100,
    y: 706,
  },
]
const LINE = 'M100 -200V262Q100 277 110.6 287.6L173.4 330.4Q184 341 184 356V600Q184 615 173.4 625.6L110.6 668.4Q100 679 100 694V1600'
const BACK = 'M168 466H128Q112 466 112 450V400Q112 384 128 384H160'
/** 依次停在哪一站；第二次出现的「写说明」是被退回来的 */
const TRIP = [0, 1, 2, 3, 2, 3, 4, 5]

const line = ref<SVGPathElement>()
const total = ref(1)
const marks = ref<number[]>([])
const at = ref(TRIP.length - 1)
const moving = ref(false)
let timer: ReturnType<typeof setTimeout>

const stop = (): number => TRIP[at.value]!
const sent = (): boolean => at.value === 4

onMounted(() => {
  // 站点在线上的位置：沿着线找纵坐标对得上的点
  const p = line.value!
  total.value = p.getTotalLength()
  marks.value = STOPS.map((s) => {
    let a = 0
    let b = total.value
    while (b - a > 0.5) {
      const m = (a + b) / 2
      if (p.getPointAtLength(m).y < s.y)
        a = m
      else b = m
    }
    return a
  })
  if (matchMedia('(prefers-reduced-motion: reduce)').matches)
    return
  at.value = 0
  const go = (): void => {
    if (at.value >= TRIP.length - 1)
      return
    at.value++
    timer = setTimeout(go, at.value === 3 || at.value === 4
      ? 1700
      : 1050)
  }
  timer = setTimeout(() => {
    moving.value = true
    go()
  }, 700)
})
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <svg class="route" :class="{ moving }" viewBox="60 0 460 800" role="img" aria-label="一条流程：取提交、归类、写说明、检查、独立评审，最后停下来等你过目。检查没通过，就退回写说明。">
    <path ref="line" class="rail" :d="LINE" />
    <path v-if="marks.length" class="gone" :d="LINE" :stroke-dasharray="`${marks[stop()]} ${total}`" />
    <path class="back" :class="{ on: sent() }" :d="BACK" />
    <path class="back head" :class="{ on: sent() }" d="m152 376 9 8-9 8" />
    <g v-for="(s, i) in STOPS" :key="s.name" :class="[s.type, { past: i < stop(), now: i === stop() }]" :transform="`translate(${s.x} ${s.y})`">
      <circle class="halo" r="26" />
      <circle class="dot" r="15" />
      <path v-if="i < stop()" class="tick" d="m-6 .5 4 4 8-9" />
      <text class="name" x="38" y="1">{{ s.name }}</text>
      <text class="who" x="38" y="24">{{ sent() && i === 2 ? '有一条没写怎么迁移，退回来改' : s.who }}</text>
    </g>
  </svg>
</template>

<style scoped>
.route { display: block; width: 100%; height: 100%; overflow: visible }
path { fill: none; stroke-linecap: round; stroke-linejoin: round }
.rail { stroke: rgb(255 255 255 / 20%); stroke-width: 12 }
.gone { stroke: #8fe3b1; stroke-width: 12 }
.moving .gone { transition: stroke-dasharray .8s cubic-bezier(.22, 1, .36, 1) }
.back { stroke: #ffb070; stroke-width: 3.5; stroke-dasharray: 2 8; opacity: .55; transition: opacity .3s, stroke-width .3s }
.back.head { stroke-dasharray: none }
.back.on { opacity: 1; stroke-width: 5 }
.dot { fill: var(--field); stroke: rgb(255 255 255 / 55%); stroke-width: 4; transition: fill .3s, stroke .3s }
.halo { fill: transparent; transition: fill .3s }
.past .dot { fill: #fff; stroke: #fff }
.tick { stroke: var(--field); stroke-width: 3.5 }
.now .dot { fill: var(--c); stroke: #fff }
.now .halo { fill: rgb(255 255 255 / 18%) }
.script { --c: #9cc8ff } .agent { --c: #d3b0ff } .check { --c: #8fe3b1 } .human { --c: #ffb070 }
text { fill: #fff }
.name { font-size: 21px; font-weight: 600 }
.who { font-size: 15px; fill: #cfe9d9 }
.now .who { fill: var(--c) }
</style>
