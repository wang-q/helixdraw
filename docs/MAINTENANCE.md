# 维护说明

## 本地核对

工作区的最低 Rust 版本见[根清单](../Cargo.toml)。根包和四个子包都在默认成员中。
默认特性覆盖 SVG、HTML 和 PDF，另开 `png` 核对位图和终端输出。

```sh
cargo fmt --all
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --all-features
python3 tools/check_features.py
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
```

[依赖检查](../tools/check_features.py)按包读取 `cargo tree`。IR、几何和排版的外部依赖只有
`ttf-parser`。写出端不引入排版或语言前端，根包与写出端各自通过 `png` 启用光栅化依赖。

[构建工作流](../.github/workflows/build.yml)在 Linux、macOS 和 Windows 上运行全部特性的测试。
Linux 还核对默认特性、最低工具链、WASM 和归档。单独复查最低工具链和 WASM 时可用下列命令。

```sh
rustup toolchain install 1.97.1 --profile minimal
cargo +1.97.1 check --locked --workspace --all-targets --all-features
rustup target add wasm32-unknown-unknown
cargo build --locked --workspace --all-features --target wasm32-unknown-unknown
```

## 归档与版本

五个包共用 `[workspace.package].version`。根清单的 `[workspace.dependencies]` 用精确版本引用同批子包。
变更记在 [CHANGELOG.md](../CHANGELOG.md) 的 `Unreleased`。维护者确定版本时一并核对四条版本要求和
`Cargo.lock`。[release.toml](../release.toml) 关闭了 cargo-release 的上传步骤，构建工作流也不上传包。

在干净的工作区运行下列命令。

```sh
cargo package --locked --workspace
python3 tools/check_packages.py
```

[归档检查](../tools/check_packages.py)在临时目录解开五份 `.crate`，逐一核对许可、声明及字体文件。
Cargo 打包时把工作区路径改为注册表版本。脚本只在解压目录中用 `[patch.crates-io]` 指回同批解开的四个子包，
复制原有锁文件，再离线运行全特性测试。首次核对前先运行全特性测试，备齐依赖缓存。

## 字体

[内置字体](../crates/helixdraw-ir/assets/fonts)随 `helixdraw-ir` 分发。
顶层的 12 份正文字体子集覆盖可打印 ASCII。`math/` 中的 20 份数学字体保留原文件和许可。
更新字体时核对字宽、轮廓、嵌入名称和许可。排版与写出端共用这份资源。

重切正文子集用 [tools/make_font_subset.py](../tools/make_font_subset.py)，需要 Python 的 fontTools。
`--list` 列出目标名、字重和来源，不下载也不写入字体。核对脚本中 Liberation Mono 和 Noto 的本机路径后，
可按不带 `.ttf` 的文件名重切一份。Arimo 和 Tinos 的来源文件首次使用时缓存于 `out/fonts/`。

```sh
python3 tools/make_font_subset.py --list
python3 tools/make_font_subset.py HxsMono-ascii
```

## 提取历史

首批文件取自 `wang-q/helixlang` 的 `ba2885dea0b94c413be94990a2c94ed10883f5eb`。
相关的 195 条历史提交保留了原作者、时间和说明。每条末尾的 `Extracted from wang-q/helixlang at`
给出原提交号。提取时只保留相关路径，核对旧版本的完整构建要回到原仓库。

`helixlang-ir`、`helixlang-geometry` 和 `helixlang-render` 的包名前缀改为 `helixdraw-`。
`helixlang-math` 同时排版普通文字、公式、列表和表格，迁入 `helixdraw-typeset`。
定位旧实现可用 `git log --follow -- crates/helixdraw-typeset/src/lib.rs`。
只有三行的 `src/types/mod.rs` 更换了依赖名，追溯它可用
`git log --follow -M40% -- crates/helixdraw-typeset/src/types/mod.rs`。
多份同文许可的复制来源可能被 Git 识别成另一份副本，核对时以原提交中的文件内容为准。
