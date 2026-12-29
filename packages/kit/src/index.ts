/** 流程格式 `flowmap/v1` 的类型，以及用 TypeScript 写流程时的小帮手。产出的都是普通 JSON，引擎只认 JSON。 */

export const FORMAT = 'flowmap/v1'

export type Schema = Record<string, unknown>

/**
 * 一条验收标准。只写一句话时：步骤由执行者自己举证，环节由独立评审来验。
 * - `run`：引擎跑这条命令，退出码 0 才算达到
 * - `by`：`self` 执行者举证 · `review` 独立评审 · `human` 用户
 * - `fix`：没达到时回到哪一步改（只用于环节和整条流程；里面只有一个会改东西的 Agent 步骤时可以省）
 */
export type Criterion
  = | string
    | { id?: string, text: string, run: string, timeout?: number, fix?: string }
    | { id?: string, text: string, by?: 'self' | 'review' | 'human', fix?: string }

export interface Output { name: string, path: string, required?: boolean, schema?: Schema, desc?: string, allowOld?: boolean }

interface Common {
  id: string
  name?: string
  desc?: string
  /** 多条入边时：all（缺省）都要到；any 有一条到就行 */
  join?: 'all' | 'any'
  timeout?: number
  retries?: number
  /**
   * 没通过时退回哪一步；本环节里没有就往外层找。
   * 不把关的 agent 步骤也能写：动手后发现那一步的结论不成立，可以带着证据退回去
   */
  rejectTo?: string[]
  /** 这一步最多被打回几次，超过就问人 */
  maxReworks?: number
  /** 没通过时先记着，等后面同样写了 gather 的检查都查完，问题合成一次打回。要和 rejectTo 一起写 */
  gather?: boolean
  outputs?: Output[]
  /** 按清单逐项展开，如 `plan#/pages` 或 `inputs#/repos` */
  forEach?: { items: string, parallel?: number }
  accept?: Criterion[]
}

export interface Script extends Common {
  type: 'script'
  run?: string | string[]
  shell?: 'bash' | 'python' | 'node'
  env?: Record<string, string>
  secrets?: string[]
  onFail?: 'fail' | 'rework'
  /** 不能重复执行；中断后问人，不自动重跑 */
  once?: boolean
  /** 还没接上的平台能力 */
  unbound?: string
}

export interface Http extends Common {
  type: 'http'
  request: { url: string, method?: string, headers?: Record<string, string>, body?: unknown }
  expect?: number[]
  secrets?: string[]
  onFail?: 'fail' | 'rework'
  once?: boolean
}

export interface Agent extends Common {
  type: 'agent'
  prompt?: string
  promptFile?: string
  role?: string
  roleFile?: string
  /** 只给它看这些上游产物；不写就都给 */
  reads?: string[]
  /** 只能改这些路径 */
  writes?: string[]
  readOnly?: boolean
  tools?: { name: string, use: string, desc?: string }[]
  /** 把关节点：逐条验收别人的成果，没达到就打回 rejectTo */
  verdict?: boolean
  maxSubmits?: number
  model?: string
  /** 由当前会话自己做，不另起子 Agent */
  inline?: boolean
}

export interface Human extends Common { type: 'human', ask?: string, show?: string[], notify?: boolean }

export interface Stage {
  type: 'stage'
  id: string
  name?: string
  desc?: string
  join?: 'all' | 'any'
  goal?: string
  accept?: Criterion[]
  with?: Record<string, unknown>
  /** 引用另一个流程文件；或者直接写 nodes / edges */
  ref?: string
  nodes?: Node[]
  edges?: Edge[]
}

export type Node = Script | Http | Agent | Human | Stage

export type When = { route: string[] } | { artifact: string, pointer: string, equals: unknown }
export type Edge = string | { from: string, to: string, when?: When, default?: boolean, label?: string }

export interface FlowMap {
  format: typeof FORMAT
  id: string
  name?: string
  description?: string
  goal?: string
  accept?: Criterion[]
  inputs?: Schema
  outputs?: string[]
  rework?: 'downstream' | 'path'
  resultEnv?: string[]
  source?: string
  nodes: Node[]
  /** 不写就按 nodes 的顺序一步接一步；写 [] 则同时开始 */
  edges?: Edge[]
}

export const defineMap = (m: Omit<FlowMap, 'format'>): FlowMap => ({ format: FORMAT, ...m })

/** 直线连起来：`chain('a', 'b', 'c')` → `['a -> b', 'b -> c']` */
export const chain = (...ids: string[]): string[] => ids.slice(1).map((b, i) => `${ids[i]} -> ${b}`)
