/**
 * 把别处的 SOP 转成 flowmap。只换写法，不猜意思：转不过来的平台能力写成 `unbound`，运行前用
 * `--bind 能力=命令` 接上；原来没写验收标准的步骤补一条最弱的，并在说明里点名，让人去补真正的标准。
 */
import type { Criterion, Edge, FlowMap, Node, Output, Schema, Script, When } from './index.ts'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { defineMap } from './index.ts'

export interface Imported { files: Record<string, FlowMap>, top: string, notes: string[] }
type Raw = Record<string, any>
type Binds = Record<string, string>

const read = (f: string): string => readFileSync(f, 'utf8')
function empty(v: unknown): boolean {
  return v == null || v === '' || v === false || (typeof v === 'object' && Object.keys(v as object).length === 0)
}
const tidy = <T extends object>(o: T): T => Object.fromEntries(Object.entries(o).filter(([, v]) => !empty(v))) as T

function outputs(n: Raw): Output[] {
  return (n.artifactOutputs ?? []).filter((a: Raw) => a.path).map((a: Raw) => ({ name: a.name, path: a.path, required: !!a.required }))
}

function when(c: Raw | undefined): When | undefined {
  if (!c)
    return undefined
  return c.type === 'route'
    ? { route: c.values ?? [] }
    : { artifact: c.artifact, pointer: c.pointer ?? '', equals: c.equals ?? null }
}

/** 最弱的兜底标准：只能靠 Agent 自己说，所以要点名提醒。 */
function weak(outs: Output[], judge: boolean): Criterion[] {
  if (judge) {
    return [
      { id: 'pass', text: '没有必须返工才能继续的问题', by: 'review' },
    ]
  }
  const what = outs.length
    ? `交付物齐全（${outs.map(o => o.name).join('、')}），「要做的事」里的每一项都有着落`
    : '「要做的事」里的每一项都做到了'
  return [
    { id: 'done', text: what, by: 'self' },
  ]
}

export function friday(root: string, key: string, binds: Binds = {}): Imported {
  const files: Record<string, FlowMap> = {}
  const notes: string[] = []

  const inRoot = (f: string): string => join(root, f)
  const role = (k?: string): string | undefined => {
    const f = [`${k}.prompt.md`, `${k}.md`].map(x => join(root, 'roles', x)).find(x => k && existsSync(x))
    return f && read(f)
  }
  const bind = (cap: string, at: string, params: unknown): Pick<Script, 'env' | 'run' | 'unbound'> => {
    const env = empty(params)
      ? undefined
      : {
          FLOWMAP_PARAMS: JSON.stringify(params),
        }
    if (binds[cap])
      return { env, run: binds[cap] }
    notes.push(`${at} 用了平台能力 ${cap}，运行前要接上：--bind '${cap}=命令'`)
    return { env, unbound: cap }
  }

  function node(n: Raw, sop: string): Node {
    const cfg: Raw = n.config ?? {}
    const at = `${sop}/${n.key}`
    const name: string = n.name || n.key
    const outs = outputs(n)
    const scope = n.executionScope
    let forEach: { items: string, parallel: number } | undefined
    if (scope?.items) {
      forEach = {
        items: scope.items,
        parallel: Number.isInteger(scope.concurrency)
          ? scope.concurrency
          : 3,
      }
    }
    else if (scope === 'repositories') {
      forEach = { items: 'inputs#/repositories', parallel: 3 }
      notes.push(`${at} 按仓执行：运行时用输入 repositories 给出仓库列表`)
    }
    const join = n.join === 'none_failed_min_one_success'
      ? ('any' as const)
      : undefined
    const head = {
      id: n.key as string,
      name,
      desc: n.description,
      join,
    }
    const base = {
      ...head,
      timeout: n.timeoutSeconds,
      rejectTo: n.rejectTo,
      maxReworks: n.maxReworks,
      outputs: outs,
      forEach,
    }
    const judge = !empty(n.rejectTo)

    switch (n.type) {
      case 'sop': {
        const ref: string = (n.sopRef ?? cfg.sopRef).key
        sop_(ref)
        if (judge)
          notes.push(`${at} 在环节上写了 rejectTo，这里要写到环节里面的节点上，已忽略`)
        return tidy({ ...head, type: 'stage', ref: `${ref}.json` })
      }
      case 'script': {
        const onFail = cfg.failureKind === 'gate' && judge
          ? ('rework' as const)
          : undefined
        if (n.builtin) {
          return tidy({
            ...base,
            type: 'script',
            secrets: cfg.secrets,
            onFail,
            ...bind(n.builtin, at, n.params),
          })
        }
        const run = cfg.scriptFile
          ? [
              ...(cfg.scriptLibs ?? []),
              cfg.scriptFile,
            ].map((f: string) => read(inRoot(f))).join('\n\n')
          : (cfg.script ?? cfg.command)
        return tidy({
          ...base,
          type: 'script',
          secrets: cfg.secrets,
          onFail,
          run,
          shell: cfg.interpreter === 'python'
            ? 'python'
            : undefined,
        })
      }
      case 'agent': {
        const list = (t: string, v?: string[]): string[] => v?.length
          ? [`${t}：\n${v.map(x => `- ${x}`).join('\n')}`]
          : []
        const prompt = [
          cfg.prompt || n.description || name,
          ...list('交付物', cfg.deliverables),
        ].join('\n\n')
        const gates: string[] = cfg.gates ?? []
        if (!gates.length)
          notes.push(`${at} 原来没有写验收标准，补了一条最弱的，建议换成能核对的`)
        const accept: Criterion[] = gates.length
          ? gates.map((text, i) => ({
              id: `g${i + 1}`,
              text,
              by: judge ? ('review' as const) : ('self' as const),
            }))
          : weak(outs, judge)
        return tidy({
          ...base,
          type: 'agent',
          prompt,
          role: role(n.role),
          readOnly: !!n.readOnly,
          verdict: judge,
          accept,
        })
      }
      case 'llm': {
        const o: Output = outs[0] ?? { name: cfg.outputArtifact ?? 'output', path: `.flowmap-out/${n.key}.json`, required: true }
        const schema: Schema = cfg.outputSchema ?? { type: 'object' }
        return tidy({
          ...base,
          type: 'agent',
          prompt: cfg.prompt || name,
          readOnly: true,
          outputs: [
            { ...o, schema },
            ...outs.slice(1),
          ],
          accept: weak([o], false),
        })
      }
      case 'judge': {
        const accept: Criterion[] = (cfg.criteria ?? []).map((text: string, i: number) => ({ id: `c${i + 1}`, text, by: 'review' }))
        return tidy({
          ...base,
          type: 'agent',
          prompt: cfg.question || name,
          readOnly: true,
          verdict: true,
          accept: accept.length
            ? accept
            : weak(outs, true),
        })
      }
      case 'human':
      case 'approval': {
        if (cfg.onTimeout)
          notes.push(`${at} 有等人超时后的自动处理（${cfg.onTimeout}），这里一直等人，不自动放行`)
        return tidy({
          ...head,
          rejectTo: n.rejectTo,
          maxReworks: n.maxReworks,
          type: 'human',
          ask: cfg.body || cfg.prompt || name,
          show: cfg.artifacts,
          notify: cfg.kind === 'notify',
        })
      }
      default:
        return tidy({
          ...base,
          type: 'script',
          ...bind(`friday.${n.type}`, at, cfg),
        })
    }
  }

  function sop_(k: string): void {
    const file = `${k}.json`
    if (files[file])
      return
    const src = join(root, 'sops', file)
    if (!existsSync(src))
      throw new Error(`没有 SOP ${k}（${src}）`)
    const d: Raw = JSON.parse(read(src))
    const c: Raw = d.content ?? d
    const out = (files[file] = defineMap({
      id: k,
      name: d.name || k,
      description: d.description,
      source: `friday:${k}`,
      nodes: [],
      edges: [],
    }))
    if (k === key) {
      const kinds: Raw = {
        string: 'string',
        text: 'string',
        boolean: 'boolean',
        number: 'number',
        integer: 'integer',
      }
      const props = (c.inputs ?? []).map((i: Raw) => [
        i.name,
        tidy({ type: kinds[i.type], description: i.description || i.label, default: i.default }),
      ])
      // Friday 打回只重来"目标到打回人之间"的节点，保持原语义
      Object.assign(out, {
        rework: 'path',
        resultEnv: ['FRIDAY_RESULT_FILE'],
      })
      out.inputs = {
        type: 'object',
        properties: Object.fromEntries(props),
        required: (c.inputs ?? []).filter((i: Raw) => i.required).map((i: Raw) => i.name),
      }
    }
    out.nodes = (c.nodes ?? []).map((n: Raw) => node(n, k))
    out.edges = (c.edges ?? []).map((e: Raw): Edge => tidy({
      from: e.from,
      to: e.to,
      when: when(e.condition),
      default: !!e.default,
      label: e.label,
    }))
  }

  sop_(key)
  return { files, top: `${key}.json`, notes }
}

export function loopforge(path: string): Imported {
  const d: Raw = JSON.parse(read(path))
  const wf: Raw = d.Workflow ?? d.workflow ?? d
  const agents = new Map<string, Raw>((d.Agents ?? d.agents ?? []).map((a: Raw) => [a.id, a]))
  const rules = (d.Rules ?? []).map((r: Raw) => r.content).filter(Boolean).join('\n\n')
  const notes: string[] = []
  const cap = new Map<string, number>() // 原来记在打回的人身上，这里记在被打回的步骤上
  for (const n of wf.nodes) {
    if (n.rejectTo && n.maxReworks)
      cap.set(n.rejectTo, Math.max(cap.get(n.rejectTo) ?? 0, n.maxReworks))
  }

  const nodes: Node[] = wf.nodes.map((n: Raw): Node => {
    const outs = outputs(n)
    const judge = !!n.rejectTo
    const base = {
      id: n.id as string,
      name: n.name || n.id,
      join: n.joinRule === 'none_failed_min_one_success'
        ? ('any' as const)
        : undefined,
      rejectTo: judge
        ? [n.rejectTo]
        : [],
      maxReworks: cap.get(n.id),
      outputs: outs,
      forEach: n.executionScope === 'repositories'
        ? { items: 'inputs#/repositories' }
        : undefined,
    }
    switch (n.type) {
      case 'agent': {
        const a = agents.get(n.agentId)
        if (!a)
          notes.push(`${n.id} 的角色 ${n.agentId} 不在导出文件里`)
        notes.push(`${n.id} 的验收要求混在提示词里，补了一条最弱的标准，建议拆成能逐条核对的`)
        const prompt = ['用户的需求：{{inputs.request}}', a?.prompt, n.nodePrompt].filter(Boolean).join('\n\n')
        return tidy({
          ...base,
          type: 'agent',
          prompt,
          role: rules,
          verdict: judge,
          accept: weak(outs, judge),
        })
      }
      case 'script':
        return tidy({
          ...base,
          type: 'script',
          run: n.script ?? n.command,
          retries: Math.max(0, (n.maxAttempts ?? 1) - 1) || undefined,
          shell: n.scriptLanguage === 'python'
            ? 'python'
            : undefined,
          onFail: n.onFailure === 'reject'
            ? 'rework'
            : undefined,
        })
      case 'approval':
        return tidy({
          ...base,
          type: 'human',
          ask: n.taskPrompt || base.name,
          outputs: undefined,
          forEach: undefined,
        })
      default:
        notes.push(`${n.id} 引用了另一条流程，需要一并导出`)
        return tidy({ ...base, type: 'script', unbound: `loopforge.${n.type}:${n.sopWorkflowId ?? ''}` })
    }
  })
  const first = new Map<string, string>(wf.nodes.map((n: Raw) => [n.id, n.defaultTarget]))
  const map = defineMap({
    id: wf.id,
    name: wf.name,
    description: wf.description,
    source: `loopforge:${wf.id}`,
    resultEnv: ['LOOPFORGE_ROUTE_FILE', 'AGENTFLOW_ROUTE_FILE'],
    inputs: {
      type: 'object',
      required: ['request'],
      properties: {
        request: { type: 'string', minLength: 1, description: '要做什么' },
      },
    },
    nodes,
    edges: wf.edges.map((e: Raw): Edge => tidy({
      from: e.source,
      to: e.target,
      when: when(e.condition),
      default: first.get(e.source) === e.target,
    })),
  })
  return {
    files: { [`${wf.id}.json`]: map },
    top: `${wf.id}.json`,
    notes,
  }
}
