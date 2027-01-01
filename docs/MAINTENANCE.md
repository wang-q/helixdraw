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

## 测试范围

| 测试位置 | 核对内容 | 例子 |
| --- | --- | --- |
| 各包的 `src/` | 在实现旁核对计算结果、边界值和失败条件 | [三点定圆](../crates/helixdraw-geometry/src/geom/construction.rs)比较圆心和半径，三点共线时检查错误 |
| 各子包的 `tests/` | 只用该包的公开接口和已有依赖组合输入，核对调用方能观察到的结果 | [PNG 写出](../crates/helixdraw-render/tests/png.rs)解码位图，比较蒙版两端的透明度 |
| 根目录的 `tests/` | 通过 `helixdraw` 组合多个包，核对同一份图元在各写出端的表现 | [裁剪曲线](../tests/scene.rs)比较 SVG 画框、PDF 页面变换、PNG 尺寸和终端预览 |

生成的[字形量度表](../crates/helixdraw-typeset/src/metrics/data.rs)由[读取它的模块](../crates/helixdraw-typeset/src/metrics/mod.rs)逐项核对。
公式用排版节点构造，测试可在没有 HelixLang 和 HelixTeX 的环境中运行。

下面三条命令分别运行表中的示例。按名称过滤时，检查结果中的用例名和通过数。

```sh
cargo test --locked -p helixdraw-geometry --lib geom::construction::tests
cargo test --locked -p helixdraw-render --all-features --test png
cargo test --locked -p helixdraw --all-features --test scene
```

修复缺陷时先运行能复现问题的用例，再核对受影响的目标。每个功能连同对应测试单独提交。
一批工作结束时，按[本地核对](#本地核对)运行整个工作区的检查。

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
脚本按路径和内容比较各包 `src/`、`tests/` 和 `examples/` 中的 Rust 文件，
以及 `README.md`、`docs/` 中的 Markdown 文件和 `tests/fixtures/` 下的全部测试素材。
打包失败后，原目录可能仍有上一次的同版本归档，脚本会在测试前指出第一个不一致的文件。

Cargo 打包时把工作区路径改为注册表版本。脚本只在解压目录中用 `[patch.crates-io]` 指回同批解开的四个子包，
复制原有锁文件，再离线运行全特性测试。首次核对前先运行全特性测试，备齐依赖缓存。

同一版本反复打包时，若工作区测试通过，归档验证却找不到刚增加的接口，检查 Cargo 正在编译的子包。
Cargo 可能复用同一临时注册表先前解开的源码。把 `CARGO_TARGET_DIR` 指向一个新的空目录，
在同一环境中重新运行上面两条命令。

## 字体

[内置字体](../crates/helixdraw-ir/assets/fonts)随 `helixdraw-ir` 分发。
顶层的 12 份正文字体子集覆盖可打印 ASCII。`math/` 中的 20 份数学字体保留原文件和许可。
更新字体时核对字宽、轮廓、嵌入名称和许可。排版与写出端共用这份资源。

写出包还随测试分发一个 [CFF 轮廓的 OpenType 字体子集](../crates/helixdraw-render/tests/fixtures/README.md)。
它只含 `Hello` 用到的四个不同字母，供 SVG 和 PDF 测试覆盖另一种轮廓格式。
字体的来源、改名步骤和许可保存在同一目录。它不参与正文或公式排版。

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
