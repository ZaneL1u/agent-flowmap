import process from 'node:process'
import { withMermaid } from 'vitepress-plugin-mermaid'

const repo = 'https://github.com/ZaneL1u/agent-flowmap'
/** GitHub Pages 的项目站点挂在 /<仓库名>/ 下；部署流程会传进来，本地预览用根路径。 */
const base = `${(process.env.DOCS_BASE ?? '').replace(/\/$/, '')}/`

const config = withMermaid({
  base,
  lang: 'zh-CN',
  title: 'Agent Flowmap',
  description: '给 AI Agent 一张流程图，让它一步一步照着做完，每一步都说清楚怎样才算做完。',
  cleanUrls: true,
  lastUpdated: true,
  head: [
    [
      'link',
      { rel: 'icon', type: 'image/svg+xml', href: `${base}logo.svg` },
    ],
    [
      'meta',
      { property: 'og:title', content: 'Agent Flowmap' },
    ],
    [
      'meta',
      { property: 'og:description', content: '给 AI Agent 一张流程图，让它一步一步照着做完。' },
    ],
  ],
  markdown: {
    image: { lazyLoading: true },
    config(md) {
      // 流程模板的 {{…}} 和 Vue 的插值写法一样，行内代码里一律当普通文字
      const inline = md.renderer.rules.code_inline!
      md.renderer.rules.code_inline = (...args) => inline(...args).replace(/^<code(?! v-pre)/, '<code v-pre')
    },
  },
  // 图里全是中文，用和正文一样的字体，量出来的宽度才对
  mermaid: {
    fontFamily: '-apple-system, "PingFang SC", "Microsoft YaHei", sans-serif',
    flowchart: { curve: 'basis' },
  },
  themeConfig: {
    logo: '/logo.svg',
    nav: [
      { text: '指南', link: '/guide/what', activeMatch: '/guide/' },
      { text: '实现原理', link: '/implementation/overview', activeMatch: '/implementation/' },
      { text: '参考', link: '/reference/format', activeMatch: '/reference/' },
    ],
    sidebar: [
      {
        text: '指南',
        items: [
          { text: '它解决什么问题', link: '/guide/what' },
          { text: '快速上手', link: '/guide/quickstart' },
          { text: '接进你的 Agent', link: '/guide/agents' },
          { text: '看进度', link: '/guide/progress' },
          { text: '写好验收标准', link: '/guide/acceptance' },
          { text: '把一件事做成流程', link: '/guide/create' },
          { text: '管好很多条流程', link: '/guide/library' },
          { text: '和普通技能比', link: '/guide/compare' },
        ],
      },
      {
        text: '实现原理',
        items: [
          { text: '整体是怎么实现的', link: '/implementation/overview' },
          { text: '一次运行的全过程', link: '/implementation/walkthrough' },
          { text: '图：展开、调度、打回', link: '/implementation/graph' },
          { text: '任务书与收卷', link: '/implementation/handoff' },
          { text: '让能力弱的模型也走得稳', link: '/implementation/agent-first' },
          { text: '落盘、并发与恢复', link: '/implementation/recovery' },
          { text: '为什么这样设计', link: '/implementation/decisions' },
          { text: '遇到的问题', link: '/implementation/pitfalls' },
        ],
      },
      {
        text: '参考',
        items: [
          { text: '流程格式', link: '/reference/format' },
          { text: '命令行', link: '/reference/cli' },
          { text: '验证记录', link: '/reference/verification' },
        ],
      },
    ],
    socialLinks: [
      { icon: 'github', link: repo },
    ],
    editLink: { pattern: `${repo}/edit/main/docs/:path`, text: '在 GitHub 上修改这一页' },
    footer: { message: '以 MIT 许可证发布' },
    outline: {
      level: [2, 3],
      label: '本页内容',
    },
    docFooter: { prev: '上一篇', next: '下一篇' },
    lastUpdated: { text: '最后更新' },
    darkModeSwitchLabel: '外观',
    lightModeSwitchTitle: '切换到浅色',
    darkModeSwitchTitle: '切换到深色',
    sidebarMenuLabel: '目录',
    returnToTopLabel: '回到顶部',
    skipToContentLabel: '跳到正文',
    notFound: {
      title: '没有这一页',
      quote: '链接可能写错了，或者这一页换了位置。',
      linkText: '回到首页',
      linkLabel: '回到首页',
    },
    search: {
      provider: 'local',
      options: {
        miniSearch: {
          options: {
            // 缺省按空格和标点切词，中文整句会变成一个词，搜不到
            tokenize: (text: string) =>
              Array.from(new Intl.Segmenter('zh', { granularity: 'word' }).segment(text)).filter(x => x.isWordLike).map(x => x.segment),
          },
        },
        translations: {
          button: { buttonText: '搜索', buttonAriaLabel: '搜索' },
          modal: {
            displayDetails: '显示详情',
            resetButtonTitle: '清空',
            backButtonTitle: '关闭',
            noResultsText: '没有找到',
            footer: { selectText: '打开', navigateText: '上下移动', closeText: '关闭' },
          },
        },
      },
    },
  },
})

// 插件只让 Vite 预打包它写死的几个子依赖。bun、pnpm 的 node_modules 不提升子依赖，这几个名字解析不到，
// mermaid 用到的 CommonJS 包就会原样送进浏览器，报 “does not provide an export named 'default'”，整页空白。
// 直接预打包 mermaid，它的依赖会一起转换。
config.vite!.optimizeDeps!.include = ['mermaid']

export default config
