/** 在脚本步骤里用：读输入和上游产物，告诉引擎结果。 */
import { readFileSync, writeFileSync } from 'node:fs'
import process from 'node:process'

export interface Issue { title: string, detail?: string, item?: string }

function need(k: string): string {
  const v = process.env[k]
  if (!v)
    throw new Error(`没有 ${k}：这个脚本要由 flowmap 来跑`)
  return v
}
const json = (f: string): any => JSON.parse(readFileSync(f, 'utf8'))

export const inputs = <T = Record<string, unknown>>(): T => json(need('FLOWMAP_INPUTS')) as T

/** 逐项展开时，手里这一项 */
export const item = <T = { key: string }>(): T => JSON.parse(need('FLOWMAP_ITEM')) as T

/** 上游产物存档的路径（不是工作目录里可能已被改过的那份） */
export function artifactPath(name: string): string {
  const all = json(need('FLOWMAP_ARTIFACTS')) as Record<string, string>
  const p = all[name]
  if (!p)
    throw new Error(`没有产物 ${name}，现有：${Object.keys(all).join('、') || '无'}`)
  return p
}
export const readText = (name: string): string => readFileSync(artifactPath(name), 'utf8')
export const readJson = <T = any>(name: string): T => json(artifactPath(name)) as T

const result = (r: object): void => writeFileSync(need('FLOWMAP_RESULT_FILE'), JSON.stringify(r))

/** `warnings`：通过了，但要让用户知道的事，例如哪项检查没做成 */
export function pass(summary = '', route?: string, warnings: string[] = []): void {
  return result({
    outcome: 'pass',
    summary,
    ...(route && { route }),
    ...(warnings.length > 0 && { warnings }),
  })
}
/** 没通过：带着问题打回 rejectTo 里的步骤 */
export const rework = (issues: Issue[], target?: string): void => result({ outcome: 'rework', issues, target })
export const askHuman = (question: string): void => result({ outcome: 'human', summary: question })
