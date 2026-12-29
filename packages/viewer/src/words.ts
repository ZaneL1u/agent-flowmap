import type { By, Kind, Status } from './data.ts'

export const STATUS: Record<Status, string> = {
  ok: '完成',
  failed: '失败',
  running: '进行中',
  waiting: '等人',
  skipped: '跳过',
  pending: '未开始',
  stopped: '已停止',
}
export const KIND: Record<Kind, string> = {
  script: '脚本',
  http: 'HTTP',
  agent: 'Agent',
  human: '人工',
  check: '自动验收',
  enter: '环节',
  leave: '环节',
}
export const BY: Record<By, string> = {
  check: '引擎跑命令',
  self: '执行者举证',
  review: '独立评审',
  human: '用户',
}
export const EVENT: Record<string, string> = {
  'node.ok': '完成',
  'node.failed': '失败',
  'node.rework': '被打回',
  'node.held': '没通过，先记着',
  'submit.rejected': '交卷被拒',
  'human.waiting': '等人',
  'human.decided': '人已决定',
  'task.interrupted': '被中断',
  'run.started': '开始',
  'run.finished': '结束',
  'task.retry': '自动重试',
  'human.notified': '通知',
}

export function cut(s: string, n: number): string {
  const c = [...s]
  return c.length > n
    ? `${c.slice(0, n).join('')}…`
    : s
}
