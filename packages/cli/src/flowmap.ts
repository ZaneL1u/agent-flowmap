#!/usr/bin/env node
/** 找到这个平台的可执行文件，把自己换成它。除此之外什么都不做，每次 hook 都要经过这里。 */
import { spawnSync } from 'node:child_process'
import { readFileSync, realpathSync } from 'node:fs'
import { createRequire } from 'node:module'
import { constants } from 'node:os'
import { delimiter, join } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const NAME = '@agent-flowmap/cli'

/**
 * 直接敲 flowmap，跑起来的是不是 npm 装的这个。npm 和 bun 放的是链接，pnpm 放的是一段脚本，里面写着包的路径。
 * 跳过 node_modules/.bin：那是 npx、npm run 临时加进 PATH 的，换个终端就没有了。
 */
function onPath(): boolean {
  for (const dir of (process.env.PATH ?? '').split(delimiter)) {
    if (!dir || /[\\/]node_modules[\\/]\.bin[\\/]?$/.test(dir))
      continue
    try {
      const file = realpathSync(join(dir, 'flowmap'))
      return file === realpathSync(fileURLToPath(import.meta.url))
        || readFileSync(file).subarray(0, 8192).includes(`${NAME}/`)
    }
    catch {}
  }
  return false
}

function find(): string {
  const target = `${process.platform}-${process.arch}`
  try {
    return createRequire(import.meta.url).resolve(`${NAME}-${target}/bin/flowmap`)
  }
  catch {
    console.error(process.platform === 'win32'
      ? 'flowmap 还不支持 Windows，可以在 WSL 里用。'
      : `没有找到 ${NAME}-${target}。支持 macOS 和 Linux 的 arm64、x64。\n如果平台没错，多半是安装时跳过了可选依赖，重新装一次：npm install -g ${NAME} --include=optional`)
    process.exit(1)
  }
}

const bin = find()
const args = process.argv.slice(2)
const env = { ...process.env }
// 可执行文件的真实路径带版本，升级就变，不能写进 hook
if (!env.FLOWMAP_BIN && onPath())
  env.FLOWMAP_BIN = 'flowmap'

// 换掉当前进程，信号、终端、退出码都不用转。Node 22.15 起才有
if (process.execve)
  process.execve(bin, [bin, ...args], env)

const r = spawnSync(bin, args, { stdio: 'inherit', env })
if (r.error)
  throw r.error
process.exit(r.status ?? 128 + constants.signals[r.signal!])
