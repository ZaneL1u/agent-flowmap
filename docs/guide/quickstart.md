# 快速上手

## 让 Agent 自己装

把这段话贴给你的 Agent：

```text
帮我装上 Agent Flowmap。它让你照着流程图一步一步做事，每一步都有验收标准。
1. 运行 npm install -g @agent-flowmap/cli
2. 在这个项目里运行 flowmap install，再用 flowmap doctor 确认装好了
3. 运行 flowmap guide，读一遍
最后告诉我：装了什么，还有哪几步要我自己点（比如信任 hook），以及我手上哪些技能或文档适合改成流程。
```

下面是自己动手的做法。

## 安装

支持 macOS 和 Linux 的 arm64、x64，不支持 Windows（可以在 WSL 里用）。

```bash
npm install -g @agent-flowmap/cli
```

需要 Node 18 以上，**不需要 Rust**。pnpm、bun 也可以。装下来的是编译好的可执行文件（约 5 MB），前面有一个很薄的 Node 启动器；安装时不运行任何脚本。流程里的脚本步骤用 bash 跑，Alpine 这类默认没有的系统要先装上。

升级：装新版，再到项目里重新装一次技能说明。`flowmap doctor` 会告诉你哪里还是旧版。

```bash
npm install -g @agent-flowmap/cli@latest
```

```bash
flowmap install
```

卸载：先在项目里运行 `flowmap uninstall`，去掉技能说明和 hook，再删掉命令。

```bash
npm uninstall -g @agent-flowmap/cli
```

::: details 从源码编译

只有想改引擎，或者机器上没有 Node 时才需要。要先装 [Rust](https://rustup.rs/) 1.85 以上：

```bash
git clone https://github.com/ZaneL1u/agent-flowmap.git
cd agent-flowmap
cargo install --path crates/flowmap
```

:::

## 先跑一条不需要 Agent 的流程

把下面的内容存成 `hello.yaml`：

```yaml
format: flowmap/v1
id: hello
name: 数一数
inputs:
  type: object
  required: [dir]
  properties:
    dir: {type: string, description: 要数的目录}
outputs: [report]
nodes:
  - id: count
    type: script
    name: 数文件
    run: ls "$FLOWMAP_INPUT_DIR" | wc -l | tr -d ' ' > count.txt
    outputs: [{name: count, path: count.txt}]
  - id: report
    type: script
    name: 写结果
    run: echo "一共 $(cat count.txt) 个" > report.txt
    outputs: [{name: report, path: report.txt}]
    accept:
      - {text: 结果里有数字, run: "grep -q '[0-9]' report.txt"}
```

```bash
flowmap check hello.yaml
```

```bash
flowmap start hello.yaml -i dir=/
```

全是脚本，所以引擎自己一口气跑完，直接打印“流程已完成”和产物的位置。没写 `edges` 时，步骤按写的顺序一步接一步。

## 再跑一条要 Agent 做的

仓库里的 [`examples/bugfix.yaml`](https://github.com/ZaneL1u/agent-flowmap/blob/main/examples/bugfix.yaml) 是一条修缺陷的流程：记录现状 → 定位 → 修复 → 检查 → 独立评审 → 你验收 → 写报告。先看它长什么样：

```bash
flowmap render examples/bugfix.yaml -f text -o -
```

也可以直接在这里看<a href="../demo/bugfix.html" target="_blank" rel="noreferrer">网页版的图</a>。

到你自己的项目里，建一个 `flows/` 目录，把 bugfix.yaml 拷进去，再把 flowmap 装进你的 Agent：

```bash
flowmap install
```

用 Codex 的话，还要先信任这个项目，再在 `/hooks` 里信任刚装的几条。然后对 Agent 说：

> 按 bugfix 这个流程，修一下“订单刚好 99 元时仍收了运费”，跑测试的命令是 `python3 tests/test_price.py`。

它会用 `flowmap list` 找到这条流程，运行 `flowmap start`，之后每一步都照引擎的提示走，到人工验收时停下来问你。

想一直看着进度，另开一个终端：

```bash
flowmap watch
```

## 每次运行留下了什么

运行记录都在 `.flowmap/runs/<运行名>/` 下。引擎建这个目录时会顺手放一个 `.gitignore`，不会混进你的提交。会话断了、电脑重启了，回到同一个目录运行 `flowmap next` 就能接着走。

下一步：[接进你的 Agent](/guide/agents)、[看进度](/guide/progress)，或者用 `flowmap new` [建一条自己的流程](/guide/library)。
