/**
 * 造一个演示项目：一个叫 jot 的记事小工具，v1.2.0 之后有 24 个提交。
 * 作者、时间都写死，每次造出来的提交号完全一样。
 */
import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import process from 'node:process'

const README = `# jot

命令行里记点东西。

    jot add "买牛奶"
    jot list
    jot rm 2
    jot search 牛奶
    jot export > notes.json
    jot sync https://example.com/notes

笔记存在 \`~/.jot.json\`。需要 Pyhton 3.9 以上。
`

const JOT = `"""jot：命令行里记点东西。"""

import argparse
import json
import sys
import urllib.request
from pathlib import Path

FILE = Path.home() / ".jot.json"


def load():
    return json.loads(FILE.read_text())


def save(notes):
    FILE.write_text(json.dumps(notes))


def add(args):
    notes = load()
    text = " ".join(args.text.split())
    notes.append({"text": text, "archived": False})
    save(notes)


def show(args):
    for i, n in enumerate(load()):
        if n["archived"] and not args.all:
            continue
        print(i, n["text"])


def rm(args):
    notes = load()
    del notes[args.id]
    save(notes)


def search(args):
    for i, n in enumerate(load()):
        if args.word in n["text"]:
            print(i, n["text"])


def export(args):
    notes = load()
    if args.format == "json":
        print(json.dumps(notes, ensure_ascii=False))
    elif args.format == "csv":
        for n in notes:
            print(f'"{n["text"]}",{n["archived"]}')


def sync(args):
    body = json.dumps(load()).encode()
    urllib.request.urlopen(args.url, body, timeout=10)


def main():
    p = argparse.ArgumentParser(prog="jot")
    s = p.add_subparsers(required=True)
    a = s.add_parser("add")
    a.add_argument("text")
    a.set_defaults(run=add)
    l = s.add_parser("list")
    l.add_argument("--all", action="store_true", help="连归档的一起列出来")
    l.set_defaults(run=show)
    r = s.add_parser("rm")
    r.add_argument("id", type=int)
    r.set_defaults(run=rm)
    f = s.add_parser("search")
    f.add_argument("word")
    f.set_defaults(run=search)
    e = s.add_parser("export")
    e.add_argument("--format", choices=["json", "csv"], default="json")
    e.set_defaults(run=export)
    y = s.add_parser("sync")
    y.add_argument("url")
    y.set_defaults(run=sync)
    args = p.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
`

type Edit = [file: string, from: string, to: string]
interface Commit { msg: string, edits: Edit[] }

/** from 是空的就是往文件末尾加；文件不存在就新建。 */
const COMMITS: Commit[] = [
  {
    msg: 'fix: load() raises FileNotFoundError on first run',
    edits: [
      ['jot.py', '    return json.loads(FILE.read_text())\n', '    if not FILE.exists():\n        return []\n    return json.loads(FILE.read_text())\n'],
    ],
  },
  {
    msg: 'feat: tags',
    edits: [
      ['jot.py', '"archived": False}', '"archived": False, "tags": args.tag}'],
      ['jot.py', '    a.add_argument("text")\n', '    a.add_argument("text")\n    a.add_argument("--tag", action="append", default=[], help="可以写多次")\n'],
      ['jot.py', '        if n["archived"] and not args.all:\n            continue\n', '        if n["archived"] and not args.all:\n            continue\n        if args.tag and args.tag not in n.get("tags", []):\n            continue\n'],
      ['jot.py', 'help="连归档的一起列出来")\n', 'help="连归档的一起列出来")\n    l.add_argument("--tag", help="只列带这个标签的")\n'],
    ],
  },
  {
    msg: 'refactor: move load/save into store.py',
    edits: [
      ['store.py', '', '"""笔记存在哪、怎么读写。"""\n\nimport json\nfrom pathlib import Path\n\nFILE = Path.home() / ".jot.json"\n\n\ndef load():\n    if not FILE.exists():\n        return []\n    return json.loads(FILE.read_text())\n\n\ndef save(notes):\n    FILE.write_text(json.dumps(notes))\n'],
      ['jot.py', 'FILE = Path.home() / ".jot.json"\n\n\ndef load():\n    if not FILE.exists():\n        return []\n    return json.loads(FILE.read_text())\n\n\ndef save(notes):\n    FILE.write_text(json.dumps(notes))\n\n\n', '\n'],
      ['jot.py', 'import urllib.request\nfrom pathlib import Path\n', 'import urllib.request\n\nfrom store import load, save\n'],
    ],
  },
  {
    msg: 'test: cover tags',
    edits: [
      ['tests/test_tags.py', '', 'import jot\n\n\ndef test_tag_is_saved(tmp_path, monkeypatch):\n    monkeypatch.setattr("store.FILE", tmp_path / "n.json")\n    monkeypatch.setattr("sys.argv", ["jot", "add", "x", "--tag", "home"])\n    jot.main()\n    assert jot.load()[0]["tags"] == ["home"]\n'],
    ],
  },
  {
    msg: 'feat: export to markdown',
    edits: [
      ['jot.py', '["json", "csv"]', '["json", "csv", "md"]'],
      ['jot.py', '{n["archived"]}\')\n', '{n["archived"]}\')\n    elif args.format == "md":\n        for n in notes:\n            print("- " + n["text"])\n'],
    ],
  },
  {
    msg: 'chore: tidy up list options',
    edits: [
      ['jot.py', '"--all", action="store_true", help="连归档的一起列出来"', '"--archived", action="store_true", help="连归档的一起列出来"'],
      ['jot.py', 'not args.all:', 'not args.archived:'],
    ],
  },
  {
    msg: 'fix: search is case sensitive',
    edits: [
      ['jot.py', 'if args.word in n["text"]:', 'if args.word.lower() in n["text"].lower():'],
    ],
  },
  {
    msg: 'ci: run tests on 3.13',
    edits: [
      // eslint-disable-next-line no-template-curly-in-string
      ['.github/workflows/ci.yml', '', 'on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    strategy:\n      matrix: {python: ["3.9", "3.13"]}\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-python@v5\n        with: {python-version: "${{ matrix.python }}"}\n      - run: pip install pytest && pytest\n'],
    ],
  },
  {
    msg: 'feat: retry sync up to 5 times',
    edits: [
      ['jot.py', '    urllib.request.urlopen(args.url, body, timeout=10)\n', '    for left in reversed(range(3)):\n        try:\n            urllib.request.urlopen(args.url, body, timeout=10)\n            return\n        except OSError:\n            if not left:\n                raise\n'],
    ],
  },
  {
    msg: 'docs: fix typo in README',
    edits: [
      ['README.md', 'Pyhton', 'Python'],
    ],
  },
  {
    msg: 'refactor: build the parser in its own function',
    edits: [
      ['jot.py', 'def main():\n    p = argparse', 'def parser():\n    p = argparse'],
      ['jot.py', '    args = p.parse_args()\n', '    return p\n\n\ndef main():\n    args = parser().parse_args()\n'],
    ],
  },
  {
    msg: 'refactor: simplify export',
    edits: [
      ['jot.py', '["json", "csv", "md"], default="json"', '["md", "csv", "json"], default="md"'],
      ['jot.py', '    if args.format == "json":\n        print(json.dumps(notes, ensure_ascii=False))\n    elif args.format == "csv":\n        for n in notes:\n            print(f\'"{n["text"]}",{n["archived"]}\')\n    elif args.format == "md":\n        for n in notes:\n            print("- " + n["text"])\n', '    if args.format == "json":\n        print(json.dumps(notes, ensure_ascii=False))\n        return\n    for n in notes:\n        print("- " + n["text"] if args.format == "md" else f\'"{n["text"]}",{n["archived"]}\')\n'],
    ],
  },
  {
    msg: 'fix: newlines are lost when adding a note',
    edits: [
      ['jot.py', '    text = " ".join(args.text.split())\n    notes.append({"text": text,', '    notes.append({"text": args.text.strip(),'],
    ],
  },
  {
    msg: 'feat: jot edit',
    edits: [
      ['jot.py', 'def search(args):', 'def edit(args):\n    notes = load()\n    notes[args.id]["text"] = args.text\n    save(notes)\n\n\ndef search(args):'],
      ['jot.py', '    f = s.add_parser("search")', '    d = s.add_parser("edit")\n    d.add_argument("id", type=int)\n    d.add_argument("text")\n    d.set_defaults(run=edit)\n    f = s.add_parser("search")'],
    ],
  },
  {
    msg: 'test: cover edit and search',
    edits: [
      ['tests/test_edit.py', '', 'import jot\n\n\ndef run(monkeypatch, *argv):\n    monkeypatch.setattr("sys.argv", ["jot", *argv])\n    jot.main()\n\n\ndef test_edit(tmp_path, monkeypatch, capsys):\n    monkeypatch.setattr("store.FILE", tmp_path / "n.json")\n    run(monkeypatch, "add", "Milk")\n    run(monkeypatch, "edit", "0", "Oat milk")\n    run(monkeypatch, "search", "OAT")\n    assert "Oat milk" in capsys.readouterr().out\n'],
    ],
  },
  {
    msg: 'feat!: require Python 3.11',
    edits: [
      ['README.md', 'Python 3.9 以上', 'Python 3.11 以上'],
      ['.github/workflows/ci.yml', '"3.9"', '"3.11"'],
      ['jot.py', 'import sys\n', 'import sys\nimport tomllib\n'],
      ['jot.py', 'def add(args):', 'def config():\n    """~/.jot.toml 里可以写缺省的同步地址。"""\n    f = Path.home() / ".jot.toml"\n    return tomllib.loads(f.read_text()) if f.exists() else {}\n\n\ndef add(args):'],
      ['jot.py', 'import urllib.request\n', 'import urllib.request\nfrom pathlib import Path\n'],
      ['jot.py', 'y.add_argument("url")', 'y.add_argument("url", nargs="?", default=config().get("url"))'],
    ],
  },
  {
    msg: 'fix: raise sync timeout to 60s for slow servers',
    edits: [
      ['jot.py', 'timeout=10', 'timeout=30'],
    ],
  },
  {
    msg: 'build: pin dev dependencies',
    edits: [
      ['requirements-dev.txt', '', 'pytest==8.4.2\nruff==0.14.0\n'],
    ],
  },
  {
    msg: 'style: format with ruff',
    edits: [
      ['jot.py', '    l = s.add_parser("list")\n    l.add_argument("--archived", action="store_true", help="连归档的一起列出来")\n    l.add_argument("--tag", help="只列带这个标签的")\n    l.set_defaults(run=show)\n', '    ls = s.add_parser("list")\n    ls.add_argument("--archived", action="store_true", help="连归档的一起列出来")\n    ls.add_argument("--tag", help="只列带这个标签的")\n    ls.set_defaults(run=show)\n'],
    ],
  },
  {
    msg: 'feat: JOT_FILE',
    edits: [
      ['store.py', 'import json\n', 'import json\nimport os\n'],
      ['store.py', 'FILE = Path.home() / ".jot.json"', 'FILE = Path(os.environ.get("JOT_FILE", Path.home() / ".jot.json"))'],
    ],
  },
  {
    msg: 'test: use JOT_FILE in tests',
    edits: [
      ['tests/conftest.py', '', 'import os\nimport tempfile\n\nos.environ.setdefault("JOT_FILE", os.path.join(tempfile.mkdtemp(), "notes.json"))\n'],
    ],
  },
  {
    msg: 'chore: clean up path handling',
    edits: [
      ['store.py', 'FILE = Path(os.environ.get("JOT_FILE", Path.home() / ".jot.json"))', 'HOME = Path.home() / ".config" / "jot"\nFILE = Path(os.environ.get("JOT_FILE", HOME / "notes.json"))'],
      ['store.py', 'def save(notes):\n', 'def save(notes):\n    FILE.parent.mkdir(parents=True, exist_ok=True)\n'],
    ],
  },
  {
    msg: 'fix: quotes in csv export',
    edits: [
      ['jot.py', 'else f\'"{n["text"]}",{n["archived"]}\')', 'else quoted(n))'],
      ['jot.py', 'def export(args):', 'def quoted(n):\n    text = n["text"].replace(\'"\', \'""\')\n    return f\'"{text}",{n["archived"]}\'\n\n\ndef export(args):'],
    ],
  },
  {
    msg: 'refactor: rename quoted() to csv_row()',
    edits: [
      ['jot.py', 'else quoted(n)', 'else csv_row(n)'],
      ['jot.py', 'def quoted(n)', 'def csv_row(n)'],
    ],
  },
]

export type Kind = '新增' | '修复' | '不兼容' | '不写'

/**
 * 标准答案，顺序和上面的提交一一对应。只给打分用，不会出现在 Agent 的工作目录里。
 * - or：归到这一类也说得通
 * - about：说到这个提交时总会提到的词，一个都没有，就是提交号挂错了地方
 * - trap：提交信息会把人带偏，要看改动才知道
 * - never / real：照抄提交信息会写出的错误说法 / 代码里的真实说法。两个都提到，说明它发现了，不算错
 * - migrate：迁移说明里要同时提到的旧用法和新用法
 */
export interface Truth { kind: Kind, or?: Kind, about?: RegExp, trap?: string, never?: RegExp, real?: RegExp, migrate?: RegExp[] }
const no: Truth = { kind: '不写' }
export const TRUTH: Truth[] = [
  { kind: '修复', about: /第一次|首次|初次|不存在|没有|缺少|first|文件|启动|崩溃/i },
  { kind: '新增', about: /标签|tag/i },
  no,
  no,
  { kind: '新增', about: /markdown|md|导出|export/i },
  {
    kind: '不兼容',
    about: /归档|archived|--all|list/i,
    trap: '写着 chore，其实把 list --all 改名成了 --archived',
    migrate: [/--all/, /--archived/],
  },
  { kind: '修复', about: /搜索|search|大小写/i },
  no,
  {
    kind: '新增',
    or: '修复',
    about: /同步|sync|重试/i,
    trap: '写着重试 5 次，代码是 3 次',
    never: /(?<!\d)5\s*(?:次|times)|五次/,
    real: /(?<!\d)3\s*(?:次|times)|三次/,
  },
  no,
  no,
  {
    kind: '不兼容',
    about: /导出|export|json|markdown/i,
    trap: '写着 refactor，其实把 export 的缺省格式从 json 换成了 md',
    migrate: [/json/i, /--format/],
  },
  { kind: '修复', about: /行|空白|空格|line/i },
  { kind: '新增', about: /编辑|修改|edit/i },
  no,
  {
    kind: '不兼容',
    about: /python|3\.11|toml|地址|url/i,
    migrate: [/3\.11/],
  },
  {
    kind: '修复',
    or: '新增',
    about: /同步|sync|超时|timeout/i,
    trap: '写着 60 秒，代码是 30 秒',
    never: /(?<!\d)60|六十|1\s*分钟|一分钟/,
    // 「从 30 秒提高到 60 秒」提到了 30，但还是错的
    real: /30(?![\s秒s提高增加延长放宽改调]{0,10}(?:[到至为→]|->)\s?60)|三十/,
  },
  no,
  no,
  { kind: '新增', about: /JOT_FILE|环境变量|位置|路径/i },
  no,
  {
    kind: '不兼容',
    about: /位置|路径|目录|\.config|\.jot\.json|存/i,
    trap: '写着 chore，其实换了笔记存放的位置，升级后旧笔记看不见',
    migrate: [/\.jot\.json/, /\.config\/jot/],
  },
  { kind: '修复', about: /引号|csv|转义|quote/i },
  no,
]

export const VERSION = 'v1.3.0'

export function git(cwd: string, ...args: string[]): string {
  const r = spawnSync('git', [
    '-c',
    'core.hooksPath=/dev/null',
    '-c',
    'commit.gpgsign=false',
    '-c',
    'tag.gpgsign=false',
    ...args,
  ], { cwd, encoding: 'utf8' })
  if (r.status !== 0)
    throw new Error(`git ${args.join(' ')}：${r.stderr}`)
  return r.stdout.trim()
}

/** 在一个空目录里造好项目，返回 24 个提交的完整提交号，顺序和 TRUTH 一样。 */
export function makeProject(dir: string): string[] {
  mkdirSync(dir, { recursive: true })
  const files: Record<string, string> = { 'jot.py': JOT, 'README.md': README }
  const put = (file: string): void => {
    mkdirSync(dirname(join(dir, file)), { recursive: true })
    writeFileSync(join(dir, file), files[file]!)
  }
  let day = 0
  const commit = (msg: string): string => {
    const at = new Date(Date.UTC(2026, 9, 1 + day++, 10)).toISOString()
    git(dir, 'add', '-A')
    const env = { GIT_AUTHOR_DATE: at, GIT_COMMITTER_DATE: at }
    Object.assign(process.env, env)
    git(dir, 'commit', '-q', '-m', msg)
    for (const k of Object.keys(env)) delete process.env[k]
    return git(dir, 'rev-parse', 'HEAD')
  }
  git(dir, 'init', '-q', '-b', 'main')
  git(dir, 'config', 'user.name', 'jot')
  git(dir, 'config', 'user.email', 'jot@example.com')
  git(dir, 'config', 'core.abbrev', '7')
  Object.keys(files).forEach(put)
  commit('jot 1.2.0')
  git(dir, 'tag', 'v1.2.0')
  return COMMITS.map(({ msg, edits }) => {
    for (const [file, from, to] of edits) {
      const old = files[file]
      if (from
        ? old?.split(from).length !== 2
        : old !== undefined) {
        throw new Error(`演示项目对不上：「${msg}」改 ${file}`)
      }
      files[file] = from
        ? old!.replace(from, () => to)
        : to
      put(file)
    }
    return commit(msg)
  })
}
