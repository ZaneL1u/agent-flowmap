/** 引擎给页面的数据，对应 `crates/flowmap/src/render.rs` 的 from_map / from_run。 */
export type Kind = 'script' | 'http' | 'agent' | 'human' | 'check' | 'enter' | 'leave'
export type Status = 'pending' | 'running' | 'waiting' | 'ok' | 'failed' | 'skipped' | 'stopped'
export type By = 'check' | 'self' | 'review' | 'human'

export interface Criterion { id: string, text: string, by: By, run?: string | null, fix?: string | null }
export interface Proof { ok: boolean, evidence: string, by: By }
export interface MapNode { key: string, type: Kind, name: string, level: string, rejectTo: string[], cap: number, auto: boolean, conf: Record<string, any> & { accept?: Criterion[] } }
export interface MapEdge { id: string, from: string, to: string, label: string }
export interface Stage { name: string, goal?: string | null, accept: Criterion[] }
export interface Slot { status: Status, summary?: string, error?: string, reworks?: number, feedback?: { issues?: { title: string, detail?: string }[] }, items?: Record<string, Slot> }
export interface Run {
  status: Status
  nodes: Record<string, Slot>
  edges: Record<string, boolean | null>
  waits: Record<string, { node: string, reason: string }>
  artifacts: Record<string, { node: string, path: string }>
  /** 键是节点，逐项展开时是 `节点[项]` */
  accept: Record<string, Record<string, Proof>>
  events: Record<string, any>[]
}
export interface Data { id: string, name: string, desc?: string | null, stages: Record<string, Stage>, nodes: MapNode[], edges: MapEdge[], run?: Run }

export const isStep = (n: MapNode): boolean => n.type !== 'enter' && n.type !== 'leave'

/** 环节以出口为准：里面都走完、验收过了才算完成 */
export function statusOf(run: Run, n: MapNode): Status {
  const own = run.nodes[n.key]?.status ?? 'pending'
  if (n.type !== 'enter' || own !== 'ok')
    return own
  const end = run.nodes[`${n.key}/$end`]?.status ?? 'ok'
  return end === 'pending'
    ? 'running'
    : end
}

/** 一条标准目前的结论；逐项展开时有多条，全部达到才算达到 */
export function proofs(run: Run | undefined, node: string, id: string): (Proof & { item: string })[] {
  return Object.entries(run?.accept ?? {})
    .filter(([k]) => k === node || k.startsWith(`${node}[`))
    .flatMap(([k, m]) => (m[id]
      ? [
          {
            ...m[id],
            item: k.slice(node.length),
          },
        ]
      : []))
}

/** 环节的标准由哪个节点来验（自动生成的验收节点） */
export function stageGate(d: Data, stage: string, id: string): string | undefined {
  return d.nodes.find(n => n.level === stage && n.auto && n.conf.accept?.some(c => c.id === id))?.key
}

export function tally(d: Data, list: { node: string, c: Criterion }[]): { met: number, all: number } {
  const met = list.filter(({ node, c }) => {
    const p = proofs(d.run, node, c.id)
    return p.length > 0 && p.every(x => x.ok)
  }).length
  return { met, all: list.length }
}
