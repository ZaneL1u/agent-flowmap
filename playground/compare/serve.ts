/** 本机页面：填 key、选模型，看几边同时跑。只听 127.0.0.1。 */
import type { Arm, Lab, Provider } from './lab.ts'
import { spawnSync } from 'node:child_process'
import process from 'node:process'
import { ARMS, compare, flowmap, PROVIDERS, save, usage } from './lab.ts'
import page from './page.html'

interface Ask { provider: Provider, model: string, base?: string, key?: string, arms: Arm[] }

function info(): object {
  let engine = ''
  try {
    engine = spawnSync(flowmap(), ['--version'], { encoding: 'utf8' }).stdout.trim()
  }
  catch {}
  return {
    engine,
    arms: ARMS,
    providers: Object.entries(PROVIDERS).map(([id, p]) => ({
      id,
      name: p.name,
      base: p.base,
      models: p.models,
      needsKey: !!p.key,
      hasKey: !!(p.key && process.env[p.key]),
    })),
  }
}

function view(lab: Lab, saved: string): object {
  return {
    ...lab.setup,
    saved,
    sides: lab.sides.map(s => ({
      arm: s.arm,
      state: s.state,
      note: s.note,
      ms: s.ms,
      nodes: s.nodes,
      retries: s.retries,
      dir: s.dir,
      score: s.score,
      ...usage(s),
      log: s.events.filter(e => e.type !== 'use').slice(-60),
    })),
  }
}

export function serve(port: number, out: string): void {
  let lab: Lab | undefined
  let saved = ''
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port,
    routes: { '/': page },
    async fetch(req) {
      const { pathname } = new URL(req.url)
      const self = `127.0.0.1:${server.port}`
      // 这里能在你电脑上跑命令，别的网页发来的一律不理
      if (req.headers.get('host') !== self || (req.method === 'POST' && req.headers.get('origin') !== `http://${self}`))
        return new Response('只能从本机页面打开', { status: 403 })
      if (pathname === '/api/info')
        return Response.json(info())
      if (pathname === '/api/state') {
        return Response.json(lab
          ? view(lab, saved)
          : null)
      }
      const busy = lab?.sides.some(s => s.state === 'running')
      if (pathname === '/api/stop' && req.method === 'POST') {
        lab?.stop()
        return Response.json({})
      }
      if (pathname === '/api/start' && req.method === 'POST') {
        const a = await req.json() as Ask
        const p = PROVIDERS[a.provider]
        const key = a.key?.trim() || (p?.key ? process.env[p.key] : '')
        const error = busy
          ? '上一次还没跑完'
          : !p || !a.model?.trim()
              ? '先选模型'
              : p.key && !key
                ? '先填 key'
                : a.provider === 'custom' && !a.base?.trim()
                  ? '先填接口地址'
                  : !a.arms?.length || a.arms.some(x => !(x in ARMS))
                      ? '至少选一边'
                      : ''
        if (error)
          return Response.json({ error }, { status: 400 })
        try {
          const now = lab = compare({
            provider: a.provider,
            model: a.model.trim(),
            base: a.base?.trim(),
            key,
          }, a.arms)
          saved = ''
          void now.done.then(() => {
            if (now.sides.every(s => s.state === 'done'))
              saved = save(now, out)
          })
        }
        catch (e) {
          return Response.json({ error: (e as Error).message }, { status: 400 })
        }
        return Response.json({})
      }
      return new Response('没有这个地址', { status: 404 })
    },
  })
  process.stdout.write(`打开 http://127.0.0.1:${server.port}/\nkey 只留在这个进程的内存里，关掉就没了。\n`)
}
