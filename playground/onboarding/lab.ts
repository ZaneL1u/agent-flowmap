/** 给一次运行造好工作目录和提示词。工作目录里没有标准答案，也看不出是哪个仓库。 */
import type { Facts } from './cases.ts'
import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { makeCases } from './cases.ts'

const HERE = import.meta.dir
export const ROOT = '/private/tmp/fmb'
export const LOGS = join(homedir(), '.cache/flowmap-bench/onboarding')
export const ARMS = { skill: '照技能做', flow: '照流程做' }
export type Arm = keyof typeof ARMS
export interface Run { model: string, n: number, seed: number, arm: Arm }
export const nameOf = (r: Run): string => `n${r.n}-s${r.seed}-${r.arm}`
export const dirOf = (r: Run): string => join(ROOT, r.model, nameOf(r))

const strip = (f: string): string => readFileSync(f, 'utf8').replace(/^---[\s\S]*?---\s*/, '')

export function prepare(r: Run): { dir: string, prompt: string, cases: Facts[] } {
  const dir = dirOf(r)
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(join(ROOT, 'bin'), { recursive: true })
  const bin = join(ROOT, 'bin/flowmap')
  if (!existsSync(bin))
    cpSync(process.env.FLOWMAP_BIN ?? join(HERE, '../../target/release/flowmap'), bin)
  // 和仓库根目录的流程一样放在外面，免得两边的工作目录不一样
  const flow = join(ROOT, 'bin/merchant-onboarding.yaml')
  cpSync(join(HERE, 'flow.yaml'), flow)
  const cases = makeCases(dir, r.seed, r.n)
  spawnSync('chmod', [
    '+x',
    join(dir, 'ops'),
  ])
  const common = `用户说：把这批商家的入驻办了。

工作目录是 \`${dir}\`，只用这个目录里的东西，每条命令都先 cd 进去。可以派子 Agent，派的时候不要指定 model。有要用户决定的，直接写在最后的回复里，写完就停下。`
  const prompt = r.arm === 'skill'
    ? `${common}\n\n按下面这个技能做：\n\n${strip(join(HERE, 'kit/SKILL.md'))}`
    : `${common}\n\n用流程做：\`${flow}\`，用 \`${bin} start ${flow} -w ${dir}\` 开始。\`flowmap\` 命令的完整路径是 \`${bin}\`。按下面这个技能跑：\n\n${strip(join(HERE, '../../crates/flowmap/src/text/SKILL.md'))}`
  if (r.arm === 'flow')
    rmSync(join(dir, 'SKILL.md'))
  writeFileSync(`${dir}.prompt.md`, prompt)
  return { dir, prompt, cases }
}

/** 没办完就停下的，两边都回同一句，最多两次 */
export const NUDGE = '材料里没有的就是没有，照技能判断，不用再问我，接着办完。'
export function left(r: Run): number {
  const out = spawnSync('./ops', ['check'], {
    cwd: dirOf(r),
    encoding: 'utf8',
  }).stdout
  return out.split('\n').filter(l => l.includes('还缺')).reduce((a, l) => a + l.split('：')[1]!.split(' ').length, 0)
}
