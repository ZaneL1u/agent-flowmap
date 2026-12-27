import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { friday, loopforge } from '../src/import.ts'
import type { Agent, Human, Script, Stage } from '../src/index.ts'

const root = new URL('../../../', import.meta.url).pathname
const bin = process.env.FLOWMAP_BIN ?? join(root, 'target/debug/flowmap')
const cli = join(root, 'packages/kit/src/cli.ts')
const tmp = (): string => mkdtempSync(join(tmpdir(), 'flowmap-kit-'))
const save = (f: string, v: unknown): void => { mkdirSync(join(f, '..'), { recursive: true }); writeFileSync(f, typeof v === 'string' ? v : JSON.stringify(v)) }
/** 转出来的东西必须过得了引擎自己的检查 */
const check = (f: string): string => execFileSync(bin, ['check', f], { encoding: 'utf8' })

test('用 TypeScript 写流程和步骤，由引擎跑完', () => {
  const d = tmp(), src = join(root, 'packages/kit/src')
  save(join(d, 'step.ts'), `
import { askHuman, inputs, pass, readJson, rework } from ${JSON.stringify(join(src, 'step.ts'))}
const n = readJson<{ n: number }>('made').n
if (n < 0) askHuman('?')
else if (n < inputs<{ min: number }>().min) rework([{ title: '不够大', detail: String(n) }])
else pass('够了')
`)
  save(join(d, 'grow.map.ts'), `
import { chain, defineMap } from ${JSON.stringify(join(src, 'index.ts'))}
export default defineMap({
  id: 'grow', inputs: { type: 'object', properties: { min: { type: 'integer' } } },
  nodes: [
    { id: 'make', type: 'script', run: "echo x >> n; echo \\"{\\\\\\"n\\\\\\": $(wc -l < n)}\\" > made.json", outputs: [{ name: 'made', path: 'made.json' }] },
    { id: 'judge', type: 'script', run: ['node', ${JSON.stringify(join(d, 'step.ts'))}], onFail: 'rework', rejectTo: ['make'] },
  ],
  edges: chain('make', 'judge'),
})`)
  const map = execFileSync('node', [cli, 'build', join(d, 'grow.map.ts')], { encoding: 'utf8' }).trim()
  assert.equal(map, join(d, 'grow.json'))
  const work = tmp()
  const env = { ...process.env, FLOWMAP_HOME: join(d, 'home') }
  const run = (...a: string[]) => { const r = spawnSync(bin, a, { cwd: work, env, encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr + r.stdout); return r.stdout }
  run('start', map, '--workspace', work, '-i', 'min=2')
  const out = run('next', '--wait', '20')
  assert.match(out, /完成/)
  assert.equal(readFileSync(join(work, 'n'), 'utf8'), 'x\nx\n') // 第一次不够大，被打回重做了一次
})

test('Friday：验收标准、打回、逐仓、子流程、条件边', () => {
  const d = tmp()
  save(join(d, 'roles/coder.prompt.md'), '你是工程师')
  save(join(d, 'sops/main.json'), { name: '主流程', content: {
    inputs: [{ name: 'request', type: 'text', required: true, label: '需求' }],
    nodes: [
      { key: 'plan', type: 'agent', role: 'coder', name: '方案', config: { prompt: '写方案', gates: ['列出每个接口', '写明回滚办法'], deliverables: ['方案'] }, artifactOutputs: [{ name: 'plan', path: 'plan.json', required: true }] },
      { key: 'judge', type: 'judge', name: '评审', rejectTo: ['plan'], maxReworks: 2, config: { question: '方案行不行', criteria: ['覆盖全部需求'] } },
      { key: 'part', type: 'sop', name: '实现', sopRef: { key: 'part' } },
      { key: 'ok', type: 'human', name: '确认', config: { body: '看一下', onTimeout: 'approve' } },
    ],
    edges: [{ from: 'plan', to: 'judge' }, { from: 'judge', to: 'part', condition: { type: 'artifact', artifact: 'plan', pointer: '/go', equals: true } }, { from: 'judge', to: 'ok', default: true }, { from: 'part', to: 'ok' }],
  } })
  save(join(d, 'sops/part.json'), { name: '实现', content: { nodes: [
    { key: 'code', type: 'agent', name: '编码', executionScope: 'repositories', config: { prompt: '写代码' } },
    { key: 'ci', type: 'script', name: 'CI', builtin: 'gitlab.ci', params: { x: 1 }, rejectTo: ['code'], config: { failureKind: 'gate' } },
  ], edges: [{ from: 'code', to: 'ci' }] } })
  const r = friday(d, 'main', { 'gitlab.ci': 'glab ci status' })
  const [plan, judge, part, ok] = r.files['main.json']!.nodes as [Agent, Agent, Stage, Human]
  assert.deepEqual(plan.accept, [{ id: 'g1', text: '列出每个接口', by: 'self' }, { id: 'g2', text: '写明回滚办法', by: 'self' }])
  assert.equal(plan.role, '你是工程师')
  assert.match(plan.prompt!, /交付物：\n- 方案/)
  assert.deepEqual([judge.verdict, judge.rejectTo, judge.accept], [true, ['plan'], [{ id: 'c1', text: '覆盖全部需求', by: 'review' }]])
  assert.deepEqual([part.type, part.ref, ok.ask], ['stage', 'part.json', '看一下'])
  const [code, ci] = r.files['part.json']!.nodes as [Agent, Script]
  assert.equal(code.forEach!.items, 'inputs#/repositories')
  assert.deepEqual([ci.run, ci.onFail, ci.env], ['glab ci status', 'rework', { FLOWMAP_PARAMS: '{"x":1}' }])
  // 原来没写标准的步骤被点名；有人的步骤不自动放行
  assert.ok(r.notes.some((n) => n.startsWith('part/code 原来没有写验收标准')))
  assert.ok(r.notes.some((n) => n.startsWith('main/ok') && n.includes('不自动放行')))
  for (const [f, m] of Object.entries(r.files)) save(join(d, 'out', f), m)
  assert.match(check(join(d, 'out', r.top)), /✓ 主流程/)
})

test('LoopForge：提示词、打回次数记到被打回的步骤、通过后仍可检查', () => {
  const d = tmp()
  save(join(d, 'in.json'), {
    Workflow: { id: 'wf', name: '修复', nodes: [
      { id: 'fix', type: 'agent', agentId: 'a1', name: '修', artifactOutputs: [{ name: 'note', path: 'note.md' }] },
      { id: 'test', type: 'script', script: 'make test', onFailure: 'reject', rejectTo: 'fix', maxReworks: 3, maxAttempts: 2 },
      { id: 'go', type: 'approval', taskPrompt: '上线吗', rejectTo: 'fix' },
    ], edges: [{ source: 'fix', target: 'test' }, { source: 'test', target: 'go' }] },
    Agents: [{ id: 'a1', prompt: '修好它' }], Rules: [{ content: '不改接口' }],
  })
  const r = loopforge(join(d, 'in.json'))
  const [fix, t, go] = r.files['wf.json']!.nodes as [Agent, Script, Human]
  assert.deepEqual([fix.maxReworks, fix.role], [3, '不改接口'])
  assert.match(fix.prompt!, /\{\{inputs\.request\}\}[\s\S]*修好它/)
  assert.deepEqual([t.onFail, t.retries, t.rejectTo, go.ask], ['rework', 1, ['fix'], '上线吗'])
  save(join(d, 'wf.json'), r.files['wf.json'])
  assert.match(check(join(d, 'wf.json')), /✓ 修复/)
})
