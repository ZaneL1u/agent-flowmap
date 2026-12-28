<script setup lang="ts">
/** 真实的运行页面。它会接管滚轮，直接嵌在页面里会把读者卡住，所以先放一张图，点了再加载。 */
import { withBase } from 'vitepress'
import { ref } from 'vue'

const { page, label } = defineProps<{ page: string, label: string }>()
const live = ref(false)
</script>

<template>
  <figure class="run-viewer">
    <iframe v-if="live" :src="withBase(page)" :title="label" />
    <button v-else type="button" @click="live = true">
      <img class="light" :src="withBase('/img/run-light.webp')" :alt="label" width="1280" height="860">
      <img class="dark" :src="withBase('/img/run-dark.webp')" :alt="label" width="1280" height="860">
      <span>点开操作这张图</span>
    </button>
    <figcaption><slot /> <a :href="withBase(page)" target="_blank" rel="noreferrer">在新窗口打开</a></figcaption>
  </figure>
</template>
