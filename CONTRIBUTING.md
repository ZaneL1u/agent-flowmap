# 参与贡献

欢迎提 issue 和 PR。改动比较大时，先开个 issue 说一下想法，免得白做。

## 准备

需要：

- Rust 1.85 以上，带 rustfmt 和 clippy（用 rustup 的话，`rust-toolchain.toml` 会自动装好）
- [Bun](https://bun.com) 1.5 以上：装依赖、跑测试、做类型检查。版本低了先 `bun upgrade`
- Node 22.18 以上、Python 3 和 git：测试里会用到

```bash
bun install
cargo test
bun run test
```

TypeScript 的测试会调用 `target/debug/flowmap`，所以先跑 `cargo test`。

## 提交前

CI 会检查下面这些，本地先跑一遍：

| | Rust | TypeScript |
|---|---|---|
| 格式和规范 | `cargo fmt --all`、`cargo clippy --all-targets` | `bun run lint:fix` |
| 类型 | | `bun run typecheck` |
| 测试 | `cargo test` | `bun run test` |
| 示例流程 | `cargo run -- check examples --strict` | |
| 构建 | `cargo build --release` | `bun run build` |

- Rust 用 rustfmt 的默认格式，打开了 clippy 的 pedantic。关掉的几条和原因写在根目录的 `Cargo.toml` 里；个别地方要放行，就地写 `#[expect(…, reason = "…")]`。
- TypeScript 用 [@antfu/eslint-config](https://github.com/antfu/eslint-config)，格式由其中的 [ESLint Stylistic](https://eslint.style) 负责，不用 Prettier。
- 类型检查用 `bun check`，结果等同 TypeScript 7。`package.json` 里的 `typescript` 停在 6.0，是因为 typescript-eslint 还不支持 7。
- 加了 Rust 依赖，CI 会用 [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) 查许可证和安全公告，规则在 `deny.toml`。

## 仓库里有什么

| 目录 | 语言 | 内容 |
|---|---|---|
| `crates/flowmap` | Rust | 引擎和命令行。`src/text/` 里是给 Agent 看的说明，编译进可执行文件 |
| `packages/kit` | TypeScript | 流程的类型和编写工具、脚本步骤助手、从 Friday / LoopForge 导入。用 tsdown 打包，给 Node 22.18 以上用 |
| `packages/cli` | TypeScript | npm 包 `@agent-flowmap/cli`：找到这个平台的可执行文件，把自己换成它 |
| `packages/viewer` | TypeScript | 可视化页面，构建成一个 HTML 嵌进命令行 |
| `examples` | YAML、TypeScript | 示例流程。`research.json` 是生成的 |
| `docs` | Markdown | 文档站（VitePress） |

每个 Rust 文件管什么，见[整体是怎么实现的](docs/implementation/overview.md#代码分布)。

## 改代码

- **测试只通过真实的命令行来测**：真起后台进程、真跑脚本，Agent 用函数代替。写法照着 `crates/flowmap/tests/` 里现成的来。
- 调度规则（`sched.rs`）保持纯函数，不碰文件、时间和进程。
- 改了 `packages/viewer`，运行 `bun run build`，再重新编译 Rust，把生成的 `crates/flowmap/src/viewer.html` 一起提交。
- 改了流程格式，三处要一致：`spec.rs`、`packages/kit/src/index.ts`、`docs/reference/format.md`。
- 改了 `examples/research.map.ts`，重新生成 JSON：`bun packages/kit/src/cli.ts build examples/research.map.ts`。
- 给 Agent 看的文字（技能说明、任务书、`next` 的输出）也是接口。同一件事只在一个地方说；第一行是状态、最后一行是下一条命令，这个形状不能变，有测试守着。改完最好拿一个小模型实际跑一遍，为什么见[让能力弱的模型也走得稳](docs/implementation/agent-first.md)。

## 改文档

```bash
bun run docs:dev
```

推到 `main` 后由 GitHub Actions 构建并部署到 GitHub Pages。提交前运行 `bun run docs:build`，它会检查站内的死链接。

文档里的数字要有出处。没验证过的事写成没验证过，记进 `docs/reference/verification.md`。

`docs/public/demo/` 里的页面由 `flowmap render` 生成，示例或页面改了要重新生成：

```bash
flowmap render examples/bugfix.yaml -o docs/public/demo/bugfix.html
```

首页的标题用了只含标题那些字的字体。改了标题，重新生成，不然新的字会变成系统字体：

```bash
bun docs/.vitepress/headline-font.ts
```

## 发布 npm 包

`crates/flowmap/Cargo.toml` 和 `packages/cli/package.json` 的版本要一致，不一致时拼包会报错。

```bash
packages/cli/build.sh target/npm/bin
bun run build
bun packages/cli/pack.ts target/npm/bin target/npm/pkg
```

第一条在 macOS 上运行，需要 rustup（装好 `x86_64-apple-darwin`）和 Docker。拼好以后先发四个平台包，最后发主包，免得有人装到缺平台包的版本：

```bash
for p in cli-darwin-arm64 cli-darwin-x64 cli-linux-arm64 cli-linux-x64 cli; do npm publish --access public ./target/npm/pkg/$p; done
```

## 报告问题

请附上 `flowmap --version`、系统版本，以及运行目录里的 `events.jsonl` 和 `driver.log`。这两个文件可能含有你的任务内容，贴之前先看一眼。
