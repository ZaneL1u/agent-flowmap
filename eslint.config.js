import antfu from '@antfu/eslint-config'

export default antfu(
  {
    type: 'lib',
    // 格式全部交给 ESLint Stylistic（规则前缀 style/），不另外用 Prettier
    stylistic: {
      indent: 2,
      quotes: 'single',
      semi: false,
    },
    typescript: true,
    vue: true,
    // 仓库里的 TOML 都是 Rust 的，写法跟着 cargo 走
    toml: false,
    ignores: [
      // 由 tsdown 和 flowmap 生成的
      'crates/flowmap/src/viewer.html',
      'docs/public/demo',
      // 设计稿原型不是源码；.work 是每次跑的工作目录
      'playground/ui-restore/design',
      'playground/.work',
    ],
  },
  {
    name: 'flowmap/tests',
    files: ['**/test/*.ts'],
    rules: {
      // 测试名里有 Friday、LoopForge 这样的产品名
      'test/prefer-lowercase-title': 'off',
    },
  },
  {
    name: 'flowmap/compare',
    // 直接运行的脚本和页面，不会被别处引用
    files: ['playground/compare/*.ts', 'playground/sop/*.ts', 'playground/onboarding/*.ts'],
    rules: {
      'antfu/no-top-level-await': 'off',
      'no-console': 'off',
    },
  },
  {
    name: 'flowmap/skill',
    // 开头 allowed-tools 里的星号是权限通配符，不是强调。自动修复会删掉空格，改变匹配范围
    files: ['crates/flowmap/src/text/SKILL.md'],
    rules: {
      'markdown/no-space-in-emphasis': 'off',
    },
  },
  {
    name: 'flowmap/map-json',
    // 流程 JSON 把相关的短字段放在同一行，一个节点一眼能看完
    files: ['examples/*.json', '**/*.md/*.json'],
    rules: {
      'antfu/consistent-list-newline': 'off',
      'jsonc/object-property-newline': 'off',
    },
  },
)
