<script setup lang="ts">
/**
 * 真实的运行页面。它会接管滚轮和触摸，直接嵌在长页面里会把读者卡住，
 * 所以上面盖一层：点一下才能操作，点到别处或鼠标移开就还给页面。
 */
import { useData, withBase } from 'vitepress'
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'

const { page, label } = defineProps<{ page: string, label: string }>()
const root = ref<HTMLElement>()
const frame = ref<HTMLIFrameElement>()
const live = ref(false)
const { isDark } = useData()

/** 运行页面的深浅色跟系统走，嵌在这里要跟站点的开关走：把它那条媒体查询直接改成生效或不生效 */
const dark: CSSMediaRule[] = []
function paint(): void {
  for (const r of dark)
    r.media.mediaText = isDark.value ? 'all' : 'not all'
}
function load(): void {
  const rules = [...frame.value!.contentDocument!.styleSheets].flatMap(s => [...s.cssRules])
  // iframe 里的对象属于另一个窗口，不能用 instanceof
  dark.splice(0, dark.length, ...rules.filter((r): r is CSSMediaRule => 'media' in r && (r as CSSMediaRule).conditionText.includes('prefers-color-scheme')))
  paint()
  fit()
}
watch(isDark, paint)

/** 左右分栏时，一眼看到整条流程。窄到上下排时整条缩进去就看不清字了，保持缺省：原始大小，停在当前这一步 */
function fit(): void {
  if (frame.value && frame.value.clientWidth > 760)
    frame.value.contentDocument?.getElementById('fit')?.click()
}
function outside(e: PointerEvent): void {
  if (!root.value?.contains(e.target as Node))
    live.value = false
}

let resize: ResizeObserver | undefined
onMounted(() => {
  resize = new ResizeObserver(() => !live.value && fit())
  resize.observe(root.value!)
  document.addEventListener('pointerdown', outside)
})
onBeforeUnmount(() => {
  resize?.disconnect()
  document.removeEventListener('pointerdown', outside)
})
</script>

<template>
  <figure ref="root" class="run-viewer" @mouseleave="live = false">
    <div>
      <iframe ref="frame" :src="withBase(page)" :title="label" loading="lazy" @load="load" />
      <button v-if="!live" type="button" tabindex="-1" @click="live = true">
        <span>点一下，就能拖动、缩放、点开每一步</span>
      </button>
    </div>
    <figcaption><slot /> <a :href="withBase(page)" target="_blank" rel="noreferrer">在新窗口打开</a></figcaption>
  </figure>
</template>

<style scoped>
.run-viewer { margin: 0 }
.run-viewer > div { container-type: inline-size; position: relative; overflow: hidden; border: 1px solid var(--vp-c-divider); border-radius: 12px }
figcaption { margin-top: 12px; color: var(--vp-c-text-2); font-size: 14px; line-height: 1.7 }
figcaption a { color: var(--vp-c-brand-1); font-weight: 500; text-decoration: underline; text-underline-offset: 4px }
figcaption :deep(p) { display: inline; line-height: inherit }
iframe { display: block; width: 100%; height: 700px; border: 0 }
button { position: absolute; inset: 0; width: 100%; cursor: pointer }
/* 放在图那一侧的底部，不挡右边的文字 */
span { position: absolute; left: 16px; bottom: 16px; padding: 7px 14px; border-radius: 8px; background: var(--vp-c-brand-3); color: #fff; font-size: 14px; font-weight: 600; line-height: 1.5; opacity: 0; translate: 0 4px; transition: opacity .2s, translate .2s }
button:hover span { opacity: 1; translate: 0 }
@media (hover: none) { span { opacity: 1; translate: 0 } }
/* 窄了以后图在上、文字在下，提示留在图的那一块里 */
@container (max-width: 760px) { iframe { height: 640px } span { bottom: 240px } }
</style>
