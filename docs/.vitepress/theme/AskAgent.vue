<script setup lang="ts">
/** 「跟 AI 说」：挑一句话，改掉空格里的字，复制去贴给 Agent。每段话单独拿出来都说得完整，没装过也能直接用。 */
import { computed, nextTick, reactive, ref, useId } from 'vue'

const { initial = 'install' } = defineProps<{ initial?: string }>()

const SETUP = '没装过 flowmap 就先装：运行 npm install -g @agent-flowmap/cli，再在这个项目里运行 flowmap install。'
const HOW = '照 create-flowmap-workflow 这份技能做（刚装上、还没加载的话，直接读它的 SKILL.md）：先把原来的做法逐条列成对照清单，再拆步骤、写验收标准，检查通过后拿一个小例子试跑。'
const SHOW = '做完给我看流程图和对照清单：哪一条落到了哪一步，哪些没落进去、为什么。'

/** 每段是一句话；[前, 空格的名字, 后] 表示中间有一处要用户改 */
type Line = string | [string, 'skill' | 'doc', string]
const ASKS: { id: string, tab: string, lines: Line[] }[] = [
  {
    id: 'install',
    tab: '先装上',
    lines: [
      '帮我装上 Agent Flowmap。它让你照着流程图一步一步做事，每一步都有验收标准。',
      '1. 运行 npm install -g @agent-flowmap/cli',
      '2. 在这个项目里运行 flowmap install，再用 flowmap doctor 确认装好了',
      '3. 运行 flowmap guide，读一遍',
      '最后告诉我：装了什么，还有哪几步要我自己点（比如信任 hook），以及我手上哪些技能或文档适合改成流程。',
    ],
  },
  {
    id: 'skill',
    tab: '改一个技能',
    lines: [
      ['把 ', 'skill', ' 这个技能改成 flowmap 流程，原来的技能先不要动。'],
      SETUP,
      HOW,
      SHOW,
    ],
  },
  {
    id: 'doc',
    tab: '转一份文档',
    lines: [
      ['把 ', 'doc', ' 转成 flowmap 流程。'],
      SETUP,
      HOW,
      SHOW,
    ],
  },
  {
    id: 'done',
    tab: '留住刚做完的事',
    lines: [
      '刚才我们一起做完的这件事，以后还要反复做，把它做成一条 flowmap 流程。',
      SETUP,
      HOW,
      '以最后做成的做法为准。中途被我纠正过的地方，每一条都要变成验收标准。做完给我看流程图。',
    ],
  },
]

/** 命令单独显示，窄屏上不会从中间断开 */
const parts = (s: string): string[] => s.split(/(npm install -g \S+cli|flowmap (?:install|doctor|guide))/)

const uid = useId()
const tabs = ref<HTMLElement>()
const at = ref(Math.max(0, ASKS.findIndex(a => a.id === initial)))
const ask = computed(() => ASKS[at.value]!)
const blank = reactive({ skill: 'release-notes', doc: 'docs/release-sop.md' })
const NAME = { skill: '技能的名字', doc: '文档的路径' }
const state = ref<'idle' | 'copied' | 'failed'>('idle')
const body = ref<HTMLElement>()
let timer: ReturnType<typeof setTimeout>

function pick(i: number): void {
  at.value = (i + ASKS.length) % ASKS.length
  state.value = 'idle'
}

function key(e: KeyboardEvent): void {
  const to = {
    ArrowRight: at.value + 1,
    ArrowLeft: at.value - 1,
    Home: 0,
    End: ASKS.length - 1,
  }[e.key]
  if (to === undefined)
    return
  e.preventDefault()
  pick(to)
  void nextTick(() => tabs.value?.querySelector<HTMLElement>('[aria-selected=true]')?.focus())
}

async function copy(): Promise<void> {
  const text = ask.value.lines.map(l => typeof l === 'string'
    ? l
    : l[0] + blank[l[1]] + l[2]).join('\n')
  clearTimeout(timer)
  try {
    await navigator.clipboard.writeText(text)
    state.value = 'copied'
    timer = setTimeout(() => (state.value = 'idle'), 4000)
  }
  catch {
    // 浏览器不让写剪贴板时，选中这段话，让用户自己按复制
    state.value = 'failed'
    getSelection()?.selectAllChildren(body.value!)
  }
}
</script>

<template>
  <div class="ask">
    <div ref="tabs" class="tabs" role="tablist" aria-label="跟 AI 说什么" @keydown="key">
      <button
        v-for="(a, i) in ASKS" :id="`${uid}-${a.id}`" :key="a.id" type="button" role="tab"
        :aria-selected="i === at" :aria-controls="`${uid}-body`" :tabindex="i === at ? 0 : -1" @click="pick(i)"
      >
        {{ a.tab }}
      </button>
    </div>
    <div :id="`${uid}-body`" ref="body" class="body" role="tabpanel" :aria-labelledby="`${uid}-${ask.id}`">
      <p v-for="(l, i) in ask.lines" :key="`${ask.id}${i}`">
        <template v-if="typeof l === 'string'">
          <template v-for="(s, j) in parts(l)" :key="j">
            <code v-if="j % 2">{{ s }}</code><template v-else>
              {{ s }}
            </template>
          </template>
        </template>
        <template v-else>
          {{ l[0] }}<input v-model="blank[l[1]]" :aria-label="NAME[l[1]]" :size="Math.max(6, blank[l[1]].length)" spellcheck="false" autocomplete="off">{{ l[2] }}
        </template>
      </p>
    </div>
    <div class="foot">
      <button type="button" class="copy" @click="copy">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path v-if="state === 'copied'" d="m4 10.5 4 4 8-9" /><path v-else d="M7 7V4.5A1.5 1.5 0 0 1 8.5 3h7A1.5 1.5 0 0 1 17 4.5v7a1.5 1.5 0 0 1-1.5 1.5H13M4.5 7h7A1.5 1.5 0 0 1 13 8.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 3 15.5v-7A1.5 1.5 0 0 1 4.5 7Z" /></svg>
        {{ state === 'copied' ? '已复制' : '复制这段话' }}
      </button>
      <span role="status">{{ {
        idle: '贴给 Claude Code、Codex、Cursor 或 Antigravity',
        copied: '去贴给你的 Agent，它会接着做',
        failed: '浏览器不让自动复制。已经帮你选中，按一下复制就行',
      }[state] }}</span>
    </div>
  </div>
</template>

<style scoped>
.ask { display: flex; flex-direction: column; border-radius: 14px; background: var(--paper); color: var(--ink); box-shadow: 0 24px 48px -20px rgb(0 30 14 / 45%) }
.tabs { display: flex; gap: 4px; padding: 10px 10px 0; overflow-x: auto; scrollbar-width: none }
.tabs button { flex: none; padding: 8px 14px; border-radius: 8px; color: var(--ink-2); font-size: 15px; line-height: 1.5; transition: background-color .2s, color .2s }
.tabs button:hover { color: var(--ink) }
.tabs button[aria-selected=true] { background: var(--wash); color: var(--green-ink); font-weight: 600 }
.body { flex: 1; min-height: 232px; padding: 18px 24px 8px; font-size: 16px; line-height: 1.75 }
.body p { margin: 0 0 6px; overflow-wrap: anywhere; text-wrap: pretty }
.body code { font: 600 .92em var(--vp-font-family-mono); color: var(--green-ink); white-space: nowrap }
.body input { max-width: 100%; field-sizing: content; min-width: 4em; padding: 1px 8px; border-radius: 6px; background: var(--human-wash); color: var(--human-ink); font: inherit; font-weight: 600; line-height: 1.5; caret-color: currentcolor }
.foot { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; padding: 12px 24px 20px; color: var(--ink-2); font-size: 14px; line-height: 1.5 }
.copy { display: inline-flex; align-items: center; gap: 8px; padding: 10px 20px 10px 16px; border-radius: 9px; background: var(--go); color: #fff; font-size: 16px; font-weight: 600; line-height: 1.5; transition: background-color .2s }
.copy:hover { background: var(--go-2) }
.copy:active { translate: 0 1px }
.copy svg { width: 20px; fill: none; stroke: currentcolor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round }
@media (max-width: 640px) {
  .tabs button { padding: 8px 11px }
  .body { padding: 14px 18px 4px; font-size: 15px }
  .foot { padding: 12px 18px 18px }
  .copy { width: 100%; justify-content: center }
}
</style>
