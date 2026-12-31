/**
 * 拼出要发布的 npm 包：一个启动器，加上每个平台一个只有可执行文件的包。
 *
 * bun packages/cli/pack.ts <放可执行文件的目录> <输出目录>
 *
 * 可执行文件的目录里要有 darwin-arm64/flowmap 这样的文件，四个平台都要齐。
 */
import type { Buffer } from 'node:buffer'
import { chmodSync, copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import process from 'node:process'

/** 平台 → 文件开头几个字节里的 CPU 类型，防止放错位置 */
const TARGETS: Record<string, (b: Buffer) => boolean> = {
  'darwin-arm64': b => b.readUInt32LE(0) === 0xFEEDFACF && b.readUInt32LE(4) === 0x0100000C,
  'darwin-x64': b => b.readUInt32LE(0) === 0xFEEDFACF && b.readUInt32LE(4) === 0x01000007,
  'linux-arm64': b => b.readUInt32BE(0) === 0x7F454C46 && b.readUInt16LE(18) === 183,
  'linux-x64': b => b.readUInt32BE(0) === 0x7F454C46 && b.readUInt16LE(18) === 62,
}

const [from, out] = process.argv.slice(2)
if (!from || !out) {
  console.error('用法：bun packages/cli/pack.ts <放可执行文件的目录> <输出目录>')
  process.exit(1)
}

const here = import.meta.dirname
const root = join(here, '../..')
const { scripts: _, ...pkg } = JSON.parse(readFileSync(join(here, 'package.json'), 'utf8'))
const crate = /^version = "(.+)"$/m.exec(readFileSync(join(root, 'crates/flowmap/Cargo.toml'), 'utf8'))?.[1]
if (pkg.version !== crate)
  throw new Error(`版本对不上：packages/cli 是 ${pkg.version}，crates/flowmap 是 ${crate}`)

function put(dir: string, json: object, files: Record<string, string>, readme: string): void {
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'package.json'), `${JSON.stringify(json, null, 2)}\n`)
  writeFileSync(join(dir, 'README.md'), readme)
  copyFileSync(join(root, 'LICENSE'), join(dir, 'LICENSE'))
  for (const [to, src] of Object.entries(files)) {
    mkdirSync(join(dir, to, '..'), { recursive: true })
    copyFileSync(src, join(dir, to))
    chmodSync(join(dir, to), 0o755)
  }
}

for (const [target, is] of Object.entries(TARGETS)) {
  const bin = join(from, target, 'flowmap')
  if (!is(readFileSync(bin)))
    throw new Error(`${bin} 不是 ${target} 的可执行文件`)
  const [os, cpu] = target.split('-')
  const { name, version, license, homepage, repository } = pkg
  put(join(out, `cli-${target}`), {
    name: `${name}-${target}`,
    version,
    description: `The ${target} binary for ${name}.`,
    license,
    homepage,
    repository,
    os: [os],
    cpu: [cpu],
    files: ['bin'],
    // Yarn PnP 默认把包留在压缩包里，可执行文件要解出来才能跑
    preferUnplugged: true,
  }, { 'bin/flowmap': bin }, `# ${name}-${target}\n\nThe ${target} binary for [${name}](https://www.npmjs.com/package/${name}). Install that instead.\n`)
}

put(join(out, 'cli'), {
  ...pkg,
  optionalDependencies: Object.fromEntries(Object.keys(TARGETS).map(t => [`${pkg.name}-${t}`, pkg.version])),
}, {
  'dist/flowmap.js': join(here, 'dist/flowmap.js'),
}, readFileSync(join(here, 'README.md'), 'utf8'))

console.log(`${out}：${pkg.name}@${pkg.version} 和 ${Object.keys(TARGETS).length} 个平台包`)
