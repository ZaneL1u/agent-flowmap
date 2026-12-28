import type { Agent, Human, Script, Stage } from '../src/index.ts'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { expect, it } from 'bun:test'
import { friday, loopforge } from '../src/import.ts'

const root = new URL('../../../', import.meta.url).pathname
const bin = process.env.FLOWMAP_BIN ?? join(root, 'target/debug/flowmap')
const cli = join(root, 'packages/kit/src/cli.ts')
const tmp = (): string => mkdtempSync(join(tmpdir(), 'flowmap-kit-'))
function save(f: string, v: unknown): void {
  mkdirSync(join(f, '..'), { recursive: true })
  writeFileSync(f, typeof v === 'string'
    ? v
    : JSON.stringify(v))
}
/** 转出来的东西必须过得了引擎自己的检查 */
const check = (f: string): string => execFileSync(bin, ['check', f], { encoding: 'utf8' })

it('用 TypeScript 写流程和步骤，由引擎跑完', () => {
  const d = tmp()
  const src = join(root, 'packages/kit/src')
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
  const map = execFileSync(process.execPath, [
    cli,
    'build',
    join(d, 'grow.map.ts'),
  ], { encoding: 'utf8' }).trim()
  expect(map).toBe(join(d, 'grow.json'))
  const work = tmp()
  const env = {
    ...process.env,
    FLOWMAP_HOME: join(d, 'home'),
  }
  const run = (...a: string[]): string => {
    const r = spawnSync(bin, a, { cwd: work, env, encoding: 'utf8' })
    expect(r.status, r.stderr + r.stdout).toBe(0)
    return r.stdout
  }
  run('start', map, '--workspace', work, '-i', 'min=2')
  const out = run('next', '--wait', '20')
  expect(out).toMatch(/完成/)
  expect(readFileSync(join(work, 'n'), 'utf8')).toBe('x\nx\n') // 第一次不够大，被打回重做了一次
})

it('Friday：验收标准、打回、逐仓、子流程、条件边', () => {
  const d = tmp()
  save(join(d, 'roles/coder.prompt.md'), '你是工程师')
  save(join(d, 'sops/main.json'), {
    name: '主流程',
    content: {
      inputs: [
        {
          name: 'request',
          type: 'text',
          required: true,
          label: '需求',
        },
      ],
      nodes: [
        {
          key: 'plan',
          type: 'agent',
          role: 'coder',
          name: '方案',
          config: {
            prompt: '写方案',
            gates: ['列出每个接口', '写明回滚办法'],
            deliverables: ['方案'],
          },
          artifactOutputs: [
            { name: 'plan', path: 'plan.json', required: true },
          ],
        },
        {
          key: 'judge',
          type: 'judge',
          name: '评审',
          rejectTo: ['plan'],
          maxReworks: 2,
          config: {
            question: '方案行不行',
            criteria: ['覆盖全部需求'],
          },
        },
        {
          key: 'part',
          type: 'sop',
          name: '实现',
          sopRef: { key: 'part' },
        },
        {
          key: 'ok',
          type: 'human',
          name: '确认',
          config: { body: '看一下', onTimeout: 'approve' },
        },
      ],
      edges: [
        { from: 'plan', to: 'judge' },
        {
          from: 'judge',
          to: 'part',
          condition: {
            type: 'artifact',
            artifact: 'plan',
            pointer: '/go',
            equals: true,
          },
        },
        { from: 'judge', to: 'ok', default: true },
        { from: 'part', to: 'ok' },
      ],
    },
  })
  save(join(d, 'sops/part.json'), {
    name: '实现',
    content: {
      nodes: [
        {
          key: 'code',
          type: 'agent',
          name: '编码',
          executionScope: 'repositories',
          config: { prompt: '写代码' },
        },
        {
          key: 'ci',
          type: 'script',
          name: 'CI',
          builtin: 'gitlab.ci',
          params: { x: 1 },
          rejectTo: ['code'],
          config: { failureKind: 'gate' },
        },
      ],
      edges: [
        { from: 'code', to: 'ci' },
      ],
    },
  })
  const r = friday(d, 'main', { 'gitlab.ci': 'glab ci status' })
  const [plan, judge, part, ok] = r.files['main.json']!.nodes as [Agent, Agent, Stage, Human]
  expect(plan.accept).toEqual([
    { id: 'g1', text: '列出每个接口', by: 'self' },
    { id: 'g2', text: '写明回滚办法', by: 'self' },
  ])
  expect(plan.role).toBe('你是工程师')
  expect(plan.prompt).toMatch(/交付物：\n- 方案/)
  expect(judge).toMatchObject({
    verdict: true,
    rejectTo: ['plan'],
    accept: [
      { id: 'c1', text: '覆盖全部需求', by: 'review' },
    ],
  })
  expect(part).toMatchObject({ type: 'stage', ref: 'part.json' })
  expect(ok.ask).toBe('看一下')
  const [code, ci] = r.files['part.json']!.nodes as [Agent, Script]
  expect(code.forEach?.items).toBe('inputs#/repositories')
  expect(ci.run).toBe('glab ci status')
  expect(ci.onFail).toBe('rework')
  expect(ci.env).toEqual({ FLOWMAP_PARAMS: '{"x":1}' })
  // 原来没写标准的步骤被点名；有人的步骤不自动放行
  expect(r.notes).toContainEqual(expect.stringMatching(/^part\/code 原来没有写验收标准/))
  expect(r.notes).toContainEqual(expect.stringMatching(/^main\/ok.*不自动放行/))
  for (const [f, m] of Object.entries(r.files)) save(join(d, 'out', f), m)
  expect(check(join(d, 'out', r.top))).toMatch(/✓ 主流程/)
})

it('LoopForge：提示词、打回次数记到被打回的步骤、通过后仍可检查', () => {
  const d = tmp()
  save(join(d, 'in.json'), {
    Workflow: {
      id: 'wf',
      name: '修复',
      nodes: [
        {
          id: 'fix',
          type: 'agent',
          agentId: 'a1',
          name: '修',
          artifactOutputs: [
            { name: 'note', path: 'note.md' },
          ],
        },
        {
          id: 'test',
          type: 'script',
          script: 'make test',
          onFailure: 'reject',
          rejectTo: 'fix',
          maxReworks: 3,
          maxAttempts: 2,
        },
        {
          id: 'go',
          type: 'approval',
          taskPrompt: '上线吗',
          rejectTo: 'fix',
        },
      ],
      edges: [
        { source: 'fix', target: 'test' },
        { source: 'test', target: 'go' },
      ],
    },
    Agents: [
      { id: 'a1', prompt: '修好它' },
    ],
    Rules: [
      { content: '不改接口' },
    ],
  })
  const r = loopforge(join(d, 'in.json'))
  const [fix, t, go] = r.files['wf.json']!.nodes as [Agent, Script, Human]
  expect(fix.maxReworks).toBe(3)
  expect(fix.role).toBe('不改接口')
  expect(fix.prompt).toMatch(/\{\{inputs\.request\}\}[\s\S]*修好它/)
  expect(t.onFail).toBe('rework')
  expect(t.retries).toBe(1)
  expect(t.rejectTo).toEqual(['fix'])
  expect(go.ask).toBe('上线吗')
  save(join(d, 'wf.json'), r.files['wf.json'])
  expect(check(join(d, 'wf.json'))).toMatch(/✓ 修复/)
})
