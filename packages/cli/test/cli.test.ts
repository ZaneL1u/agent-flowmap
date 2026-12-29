import { spawnSync } from 'node:child_process'
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { expect, it } from 'bun:test'
import { build } from 'tsdown'

const pkg = join(import.meta.dirname, '..')
const system = '/usr/bin:/bin'
const node = Bun.which('node')!

const dist = mkdtempSync(join(tmpdir(), 'flowmap-cli-'))
await build({ cwd: pkg, outDir: dist, logLevel: 'silent' })

/** 摆成装好以后的样子，可执行文件用一段脚本代替，把收到的东西打出来 */
function installed(opts: { binary?: string } = {}): { dir: string, js: string } {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'flowmap-cli-')))
  const scope = join(dir, 'lib/node_modules/@agent-flowmap')
  mkdirSync(join(scope, 'cli/dist'), { recursive: true })
  mkdirSync(join(dir, 'bin'))
  cpSync(join(pkg, 'package.json'), join(scope, 'cli/package.json'))
  cpSync(join(dist, 'flowmap.js'), join(scope, 'cli/dist/flowmap.js'))
  if (opts.binary !== '') {
    const at = join(scope, `cli-${process.platform}-${process.arch}/bin`)
    mkdirSync(at, { recursive: true })
    writeFileSync(join(at, 'flowmap'), opts.binary ?? '#!/bin/sh\necho "name=$FLOWMAP_BIN"\nfor a; do echo "[$a]"; done\ncat\nexit 7\n')
    chmodSync(join(at, 'flowmap'), 0o755)
  }
  return {
    dir,
    js: join(scope, 'cli/dist/flowmap.js'),
  }
}

function run(js: string, path: string, args: string[] = [], env: Record<string, string> = {}): { code: number | null, out: string, err: string } {
  const r = spawnSync(node, [js, ...args], {
    encoding: 'utf8',
    input: 'stdin',
    env: { PATH: path, ...env },
  })
  return { code: r.status, out: r.stdout, err: r.stderr }
}

it('参数、标准输入、退出码原样传过去，不多说一个字', () => {
  const { dir, js } = installed()
  expect(run(js, `${dir}/bin:${system}`, ['a b', '', '--x=1'])).toEqual({ code: 7, out: 'name=\n[a b]\n[]\n[--x=1]\nstdin', err: '' })
})

it('敲 flowmap 就是它时，只告诉引擎这个名字，不用带版本的真实路径', () => {
  const { dir, js } = installed()
  const name = (path: string, env = {}): string => run(js, path, [], env).out.split('\n')[0]!

  // npm、bun 放的是链接
  symlinkSync('../lib/node_modules/@agent-flowmap/cli/dist/flowmap.js', join(dir, 'bin/flowmap'))
  expect(name(`${dir}/bin:${system}`)).toBe('name=flowmap')
  // 自己指定的优先
  expect(name(`${dir}/bin:${system}`, { FLOWMAP_BIN: '/opt/flowmap' })).toBe('name=/opt/flowmap')

  // pnpm 放的是脚本
  const pnpm = join(dir, 'pnpm')
  mkdirSync(pnpm)
  writeFileSync(join(pnpm, 'flowmap'), '#!/bin/sh\nexec node "$basedir/../global/v11/1a2b/node_modules/@agent-flowmap/cli/dist/flowmap.js" "$@"\n')
  expect(name(`${pnpm}:${system}`)).toBe('name=flowmap')

  // 排在前面的是别人的 flowmap
  const other = join(dir, 'other')
  mkdirSync(other)
  writeFileSync(join(other, 'flowmap'), 'x')
  expect(name(`${other}:${dir}/bin:${system}`)).toBe('name=')

  // npx 临时加的，换个终端就没有
  const npx = join(dir, 'node_modules/.bin')
  mkdirSync(npx, { recursive: true })
  symlinkSync(js, join(npx, 'flowmap'))
  expect(name(`${npx}:${system}`)).toBe('name=')
})

it('平台包没装上时说清怎么办', () => {
  const { js } = installed({ binary: '' })
  const r = run(js, system)
  expect(r.code).toBe(1)
  expect(r.err).toContain(`没有找到 @agent-flowmap/cli-${process.platform}-${process.arch}`)
  expect(r.err).toContain('--include=optional')
})

it('版本和引擎一致', () => {
  const crate = readFileSync(join(pkg, '../../crates/flowmap/Cargo.toml'), 'utf8')
  expect(crate).toContain(`\nversion = "${JSON.parse(readFileSync(join(pkg, 'package.json'), 'utf8')).version}"\n`)
})
