import type { Theme } from 'vitepress'
import DefaultTheme from 'vitepress/theme'
import RunViewer from './RunViewer.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('RunViewer', RunViewer)
  },
} satisfies Theme
