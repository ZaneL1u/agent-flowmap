import type { Theme } from 'vitepress'
import DefaultTheme from 'vitepress/theme'
import Home from './Home.vue'
import RunViewer from './RunViewer.vue'
import SkillVsFlow from './SkillVsFlow.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('Home', Home)
    app.component('RunViewer', RunViewer)
    app.component('SkillVsFlow', SkillVsFlow)
  },
} satisfies Theme
