#!/bin/sh
# 编译四个平台的可执行文件，放进 <输出目录>/<平台>/flowmap。在 macOS 上运行，需要 rustup 和 Docker。
# Linux 版在 Alpine 里编成静态的，glibc 和 musl 的系统都能用。
set -eu
out=${1:?用法：packages/cli/build.sh <输出目录>}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/../.."
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

# 依赖的源码路径会编进报错信息里，默认在用户目录下，不能带着用户名发出去
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"

mac() { # <Rust 目标> <平台>
  cargo build --release --locked --target "$1" --target-dir "$out/target-$2"
  mkdir -p "$out/$2" && cp "$out/target-$2/$1/release/flowmap" "$out/$2/flowmap"
}
linux() { # <Docker 平台> <镜像前缀> <平台>
  mkdir -p "$out/$3"
  docker run --rm --platform "linux/$1" -v "$PWD:/src:ro" -v "$out/$3:/out" -w /src -e CARGO_BUILD_JOBS "$2/rust:1-alpine" sh -euc '
    export RUSTUP_TOOLCHAIN=$RUST_VERSION # 不用 rust-toolchain.toml，免得再下一份
    apk add -q musl-dev
    cargo build --release --locked --target-dir /tmp/target
    cp /tmp/target/release/flowmap /out/flowmap'
}

pids=
mac aarch64-apple-darwin darwin-arm64 & pids="$pids $!"
mac x86_64-apple-darwin darwin-x64 & pids="$pids $!"
linux arm64 arm64v8 linux-arm64 & pids="$pids $!"
linux amd64 amd64 linux-x64 & pids="$pids $!"
for p in $pids; do wait "$p"; done
file "$out"/*/flowmap
if grep -l "$HOME" "$out"/*/flowmap; then
  echo "上面的文件里有本机路径，不能发布" >&2
  exit 1
fi
