# 晴读

一个读书记录应用的 H5。Vue 3 + Vue Router + Vite，样式写在 `.vue` 的 `<style scoped>` 里。

| 目录 | 放什么 |
|---|---|
| `src/pages/<页面>/index.vue` | 页面，路由在 `src/router.js` |
| `src/components/` | 两个以上页面共用的组件 |
| `src/styles/tokens.css` | 颜色、字号变量。样式里用变量，不写死颜色 |
| `src/data/library.js` | 数据。页面上的书、进度、目标都从这里来，不写死在模板里 |
| `src/assets/design/` | 从设计稿切出来的图 |

要兼容 Chrome 68 和 iOS 14 的老内核。
