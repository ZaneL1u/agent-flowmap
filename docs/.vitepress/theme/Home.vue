<script setup lang="ts">
import { withBase } from 'vitepress'
import AskAgent from './AskAgent.vue'
import RouteMap from './RouteMap.vue'
import RunViewer from './RunViewer.vue'
import SkillToFlow from './SkillToFlow.vue'
import SkillVsFlow from './SkillVsFlow.vue'

const VERIFY = [
  {
    by: 'check',
    c: 'check',
    who: '引擎',
    how: '跑一条命令，退出码 0 才算',
    fit: '测试、构建、行数、格式',
  },
  {
    by: 'self',
    c: 'self',
    who: '做的人',
    how: '逐条给证据，没有证据交不了卷',
    fit: '只有动手的人才说得清的事',
  },
  {
    by: 'review',
    c: 'review',
    who: '另一个 Agent',
    how: '没参与过，从头核实一遍',
    fit: '要读懂、要构造边界情况的事',
  },
  {
    by: 'human',
    c: 'human',
    who: '你',
    how: '流程停住，等你点头',
    fit: '能不能合并、能不能发出去',
  },
]
const MORE = [
  { to: '/guide/quickstart', text: '快速上手', note: '自己敲命令，先跑一条不需要 Agent 的流程' },
  { to: '/implementation/walkthrough', text: '一次运行的全过程', note: '逐条命令看引擎做了什么' },
  { to: '/guide/agents', text: '接进你的 Agent', note: '各家支持到什么程度，hook 要不要装' },
  { to: '/guide/library', text: '管好很多条流程', note: '放在哪、怎么让 Agent 挑得对' },
  { to: '/implementation/agent-first', text: '让能力弱的模型也走得稳', note: '用便宜的小模型来跑' },
  { to: '/implementation/decisions', text: '为什么这样设计', note: '为什么不直接写进提示词' },
]
</script>

<template>
  <div class="home">
    <header class="hero">
      <div class="wrap">
        <div class="lead">
          <h1><span>给 Agent 一张流程图，</span><span>让它一步一步照着做完</span></h1>
          <p>引擎决定下一步走哪，Agent 一次只领一步。每一步都写清楚怎样才算做完、由谁来验。</p>
          <section aria-label="跟 AI 说">
            <h2><span>跟 AI 说，</span><span>它自己装</span></h2>
            <AskAgent />
          </section>
        </div>
        <RouteMap class="map" />
      </div>
    </header>

    <section class="wash">
      <div class="wrap">
        <div class="head">
          <h2><span>原来的技能，</span><span>每一句都有着落</span></h2>
          <p>技能里要求都写了，做没做到，全凭 Agent 自己说。改成流程以后，能用命令查的交给引擎，要读懂的换一个 Agent 来查，要负责的留给你。</p>
        </div>
        <SkillToFlow />
        <p class="after">
          <a :href="withBase('/guide/create#一个例子-写发布说明')">看这个例子的全部文件</a>
        </p>
      </div>
    </section>

    <section>
      <div class="wrap">
        <div class="head">
          <h2><span>同一个模型，</span><span>照技能做漏了哪几句</span></h2>
          <p>给 24 个提交写发布说明，两个小模型，三种交代方式各跑 3 次，逐句核对。只有八句话的技能，次次都有没做到的。把要求写细，或者做成流程，好得多，也都还漏过一次。流程慢好几倍，换来的是错误多一道关，每条标准凭什么算过都查得到。</p>
          <p>换成一批退款工单，四个模型里有三个照技能做时会跳过独立复判，还说做了。流程跳不过去。</p>
        </div>
        <SkillVsFlow />
        <p class="after">
          <a :href="withBase('/guide/compare')">怎么比的，怎么换成你自己的模型来跑</a>
        </p>
      </div>
    </section>

    <section>
      <div class="wrap run">
        <div class="head">
          <h2>跑起来是这样</h2>
          <p>上面那条流程在一个示例项目上真实跑的一次，那时还没有「复核不写的」这一步。</p>
          <p>示例项目里有一处改动，让 <code>rm</code> 碰到不存在的编号时不再报错。写说明的 Agent 没提这件事，检查命令也查不出来。另一个 Agent 评审时对着代码发现了，前后退回两次才补齐。</p>
          <p>现在停在「人工验收」：tag 还没打，等人点头。</p>
        </div>
        <RunViewer page="/demo/release-notes-run.html" label="写发布说明的一次真实运行：检查和独立评审都已通过，正停在人工验收">
          示例项目是为这次演示造的，流程、子 Agent 和每一步的记录都是真的。
        </RunViewer>
      </div>
    </section>

    <section class="talk-band">
      <div class="wrap">
        <div class="head">
          <h2><span>它说做完了，</span><span>引擎要看证据</span></h2>
          <p>交卷时逐条核对，差什么当场说。环节的标准没达到，就退回该改的那一步，原因写进下一轮的任务书，不用你转述。</p>
          <p class="note">
            引擎的两段是原话，出自修缺陷的示例流程 <a href="https://github.com/ZaneL1u/agent-flowmap/blob/main/examples/bugfix.yaml">bugfix.yaml</a>。
          </p>
        </div>
        <ol class="talk">
          <li class="agent">
            <b>Agent</b><p>做完了。</p>
          </li>
          <li class="engine">
            <b>引擎</b>
            <pre>REJECTED，流程没有前进。改好下面的问题后重新交卷：
- 要用 --accept 逐条交代验收标准，格式见任务书
- 缺少产物 cause：.bugfix/cause.json</pre>
          </li>
          <li class="agent">
            <b>Agent</b><p>补齐了，重新交卷。</p>
          </li>
          <li class="engine">
            <b>引擎</b>
            <pre>## 这是返工（「修复环节 · 检查」没通过，第 1 次）

- 没达到：CHANGELOG.md 的「未发布」下面加了一行用户能看懂的变化：
  `git status --porcelain | grep -q CHANGELOG.md` 退出码 1</pre>
          </li>
          <li class="agent">
            <b>Agent</b><p>加上了。检查和独立评审都过了，现在要你决定：改动可以合并吗？</p>
          </li>
          <li class="you">
            <b>你</b><p>批准，或者打回并写清楚改什么。你的原话会记进验收单。</p>
          </li>
        </ol>
      </div>
    </section>

    <section>
      <div class="wrap">
        <div class="head">
          <h2><span>每条标准，</span><span>都写明谁来验</span></h2>
          <p>跑完有一张<a :href="withBase('/implementation/walkthrough#验收单')">验收单</a>，列出每条标准谁验的、凭什么，也会数出有多少条只是做的人自己说的。</p>
        </div>
        <table class="verify">
          <thead><tr><th>谁验</th><th>怎么验</th><th>适合什么</th><th>写法</th></tr></thead>
          <tbody>
            <tr v-for="v in VERIFY" :key="v.by" :class="v.c">
              <th scope="row">
                {{ v.who }}
              </th><td>{{ v.how }}</td><td>{{ v.fit }}</td><td><code>by: {{ v.by }}</code></td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <section class="close">
      <div class="wrap">
        <div>
          <h2>从最常漏步骤的那个技能开始</h2>
          <p>填上它的名字，把这段话贴给你的 Agent。原来的技能不会被改动。</p>
        </div>
        <AskAgent initial="skill" />
        <ul>
          <li v-for="m in MORE" :key="m.to">
            <a :href="withBase(m.to)">{{ m.text }}</a><span>{{ m.note }}</span>
          </li>
        </ul>
      </div>
    </section>
  </div>
</template>

<style scoped>
.home {
  --field: #0b5d36; --field-ink: #d5ecdf; --go: #14733f; --go-2: #0f5f33;
  --paper: #fff; --wash: #e3f2e8; --ink: #12241a; --ink-2: #4a6154; --rule: #cbdfd2; --rail: #a9cfb8;
  --green-ink: #14693a; --script-ink: #2b5c9e; --agent-ink: #7a42b3; --human-ink: #a84a08; --human-wash: #fdebdc;
  color: var(--ink); overflow-x: clip;
}
.dark .home {
  --field: #0a4a2b; --field-ink: #c3dfcf; --go: #1f7f49; --go-2: #278f55;
  --paper: #22332a; --wash: #15241c; --ink: #e6efe9; --ink-2: #a3b8ab; --rule: #2c3f34; --rail: #35523f;
  --green-ink: #6fd39b; --script-ink: #8ab4ee; --agent-ink: #c9a5f2; --human-ink: #f2a86e; --human-wash: #40281a;
}
.home :deep(button) { font-family: inherit }
.home :deep(:focus-visible) { outline: 3px solid #f0a062; outline-offset: 2px }
.wrap { max-width: 1440px; margin: 0 auto; padding: 0 32px }
.home > section { padding: 112px 0 }

h1, h2 { margin: 0; font-family: "FM Headline", var(--vp-font-family-base); font-weight: 900; text-wrap: balance }
h1 { font-size: clamp(34px, 5.3vw, 76px); line-height: 1.2; letter-spacing: -.02em }
h1 span { display: block; white-space: nowrap }
/* 折行只折在逗号后面 */
h2 span { display: inline-block }
h2 { font-size: clamp(27px, 3.2vw, 44px); line-height: 1.3; letter-spacing: -.01em }
p { margin: 0; line-height: 1.8; text-wrap: pretty }
.head { max-width: 760px; margin-bottom: 56px }
.head code { font-family: var(--vp-font-family-mono); font-size: .9em }
.head p { margin-top: 18px; color: var(--ink-2); font-size: 17px }
a { color: var(--green-ink); font-weight: 500; text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 4px }
a:hover { text-decoration-thickness: 2px }

/* 首屏铺到导航栏下面 */
.hero { margin-top: calc(-1 * var(--vp-nav-height)); padding: calc(var(--vp-nav-height) + 52px) 0 72px; overflow: hidden; background: var(--field); color: #fff }
.hero .wrap { display: grid; grid-template-columns: minmax(0, 1fr) 460px; gap: 48px }
.hero .lead > p { max-width: 42em; text-wrap: balance; margin-top: 20px; color: var(--field-ink); font-size: 18px }
.hero h2 { margin: 36px 0 14px; font-size: 24px }
.hero .ask { max-width: 760px }
/* 窄屏上路线从这块下面穿出来 */
.hero .lead { position: relative; z-index: 1 }
.map { height: 800px; margin-top: -40px }

.wash { background: var(--wash) }
.after { margin-top: 40px }

.run { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 820px); gap: 56px; align-items: start }
.run .head { margin: 0 }

.talk-band { background: var(--wash) }
.talk-band .wrap { display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 8fr); gap: 72px; align-items: start }
.talk-band .head { margin: 0 }
.talk { display: grid; gap: 18px; margin: 0; padding: 0; list-style: none }
.talk li { display: grid; grid-template-columns: 72px minmax(0, 1fr); gap: 20px; align-items: baseline }
.talk b { color: var(--c); font-weight: 600; text-align: right }
.talk p { justify-self: start; font-size: 18px }
.talk pre { margin: 0; padding: 18px 22px; border-radius: 10px; background: var(--field); color: #eaf6ef; font: 14px/1.8 var(--vp-font-family-mono); white-space: pre-wrap; overflow-wrap: anywhere }
.talk .agent { --c: var(--agent-ink) } .talk .engine { --c: var(--green-ink) } .talk .you { --c: var(--human-ink) }
.head .note { font-size: 14px }

.verify { width: 100%; border-collapse: collapse; text-align: left; line-height: 1.6 }
.verify thead th { padding: 0 24px 12px 0; color: var(--ink-2); font-size: 14px; font-weight: 500 }
.verify tbody :is(th, td) { padding: 22px 24px 22px 0; border-top: 1px solid var(--rule); font-size: 17px }
.verify tbody th { width: 26%; color: var(--c); font-size: 26px; font-weight: 600; line-height: 1.35 }
.verify code { color: var(--ink-2); font: 14px var(--vp-font-family-mono); white-space: nowrap }
.verify .check { --c: var(--green-ink) } .verify :is(.self, .review) { --c: var(--agent-ink) } .verify .human { --c: var(--human-ink) }

.close { background: var(--field); color: #fff }
.close .wrap { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 720px); gap: 0 56px; align-items: start }
.close .ask { grid-area: 1 / 2 / 3 / 3 }
.close p { margin-top: 18px; color: var(--field-ink); font-size: 17px }
.close ul { margin: 40px 0 0; padding: 0; list-style: none }
.close li { display: grid; gap: 0; padding: 7px 0; line-height: 1.6 }
.close li a { color: #fff; justify-self: start }
.close li span { color: var(--field-ink); font-size: 14px }

@media (max-width: 1180px) {
  .run, .talk-band .wrap, .close .wrap { grid-template-columns: minmax(0, 1fr); gap: 40px }
  .close .ask { grid-area: auto }
  .close ul { margin: 0 }
}
@media (max-width: 1000px) {
  .hero .wrap { grid-template-columns: minmax(0, 1fr) }
  .map { height: auto; max-width: 460px; margin: 0 }
  .hero { padding-bottom: 0 }
}
@media (max-width: 640px) {
  .wrap { padding: 0 20px }
  .home > section { padding: 72px 0 }
  .head { margin-bottom: 36px }
  h1 { font-size: min(8.9vw, 44px) }
  .hero .lead > p { text-wrap: pretty }
  .hero { padding-top: calc(var(--vp-nav-height) + 28px) }
  .talk li { grid-template-columns: minmax(0, 1fr); gap: 4px }
  .talk b { text-align: left }
  .talk pre { padding: 14px 16px; font-size: 13px }
  .verify thead { display: none }
  .verify tr { display: block; padding: 18px 0; border-top: 1px solid var(--rule) }
  .verify tbody :is(th, td) { display: block; width: auto; padding: 2px 0; border: 0 }
}
</style>
