# 维护说明

## 本地核对

工作区的最低 Rust 版本见[根清单](../Cargo.toml)。根包和四个子包都在默认成员中。
默认特性覆盖 SVG、HTML 和 PDF，另开 `png` 核对位图和终端输出。

```sh
cargo fmt --all
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --all-features
python3 -B -m unittest discover -s tools
python3 tools/check_features.py
RUSTDOCFLAGS="-D warnings -D missing-docs" cargo doc --locked --workspace --no-deps
RUSTDOCFLAGS="-D warnings -D missing-docs" cargo doc --locked --workspace --all-features --no-deps
```

两次 `cargo doc` 分别检查默认和全特性下公开的 API。新增类型、字段、枚举分支和方法时，用英文文档注释写清
调用条件、单位和边界情况。涉及图形的位置时要注明坐标原点和方向，例如 [`MathLayout::projected`](../crates/helixdraw-ir/src/formula.rs)
把从左上角向下量的 em 转为从基线向上量的逻辑像素。公开项缺少说明或文档链接无法解析都会使检查失败。

[依赖检查](../tools/check_features.py)先用 `cargo metadata` 检查五个包的版本、工作区路径和[直接依赖](ARCHITECTURE.md#包的分工)。
再用 `cargo tree --target all` 逐包核对传递依赖。IR、几何和排版的外部依赖只有 `ttf-parser`。
写出端不引入排版或语言前端，根包与写出端各自通过 `png` 启用光栅化依赖。

## 持续集成

[构建工作流](../.github/workflows/build.yml)在推送、拉取请求和手动触发时运行。同一分支或拉取请求有新提交时，
取消仍在执行的旧任务。除三平台测试外，下表中的任务都在 Linux 上运行。

| 任务 | 检查范围 |
| --- | --- |
| Full suite | Linux、macOS、Windows 分别跑全特性测试。Linux 另用[外部阅读器](#用独立程序核对写出结果)检查 SVG 和 PDF |
| Source and default features | 检查格式、维护工具、跨包依赖和默认特性测试，用两组特性运行 Clippy，生成默认特性的 API 文档 |
| Minimum Rust version | 从工作区清单读取最低 Rust 版本，实跑默认和全特性测试 |
| WebAssembly | 用两组特性编译 `wasm32-unknown-unknown`，不执行浏览器测试 |
| Archives and external consumers | 检查[五份归档](#归档与版本)，运行解包测试和独立调用项目 |

[Pages 工作流](../.github/workflows/pages.yml)单独验证文档示例，生成[手册和全特性 API](#本地浏览手册)。
拉取请求和其他分支只运行构建。部署任务使用 `github-pages` 环境，只有该任务需要 `pages: write` 和 `id-token: write`。

[覆盖率工作流](../.github/workflows/coverage.yml)在推送到 `main` 或手动触发时运行。[分包汇总](#查看未覆盖的代码)写入任务摘要。
逐行 HTML 报告在 Actions 保存七天，下载解压后打开 `index.html`。任务不向外部服务上传数据。

[Dependabot](../.github/dependabot.yml)每周检查版本更新。`dependabot/**` 分支的推送不触发 Build 和 Pages，
这两项检查在拉取请求上各运行一次。GitHub Actions 的更新合并到一个拉取请求。
Cargo 依赖分别提交更新。根包同时定义工作区并继承工作区依赖时，
[分组更新会误报 `No Cargo.toml!`](https://github.com/dependabot/dependabot-core/issues/17352)。
工作流用完整提交号引用 Action，行尾注释标明版本。合并依赖更新前核对最低 Rust 版本和归档检查的结果。

在本地复查最低工具链和 WASM 时可用下列命令。

```sh
rustup toolchain install 1.97.1 --profile minimal
cargo +1.97.1 test --locked --workspace
cargo +1.97.1 test --locked --workspace --all-features
rustup target add wasm32-unknown-unknown
cargo build --locked --workspace --target wasm32-unknown-unknown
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

### 按问题定位测试

从能独立复现问题的输入开始。前端把命令转成排版节点时出错，在前端保留原文和报错位置。
给定相同节点仍能复现，就从节点开始检查。跨包测试可以直接构造 `ir::Item`，再比较量框与写出的坐标。

| 要核对的结果 | 先看哪组测试 | 继续追到哪一层 |
| --- | --- | --- |
| 字面的选择、缺字回退和进宽 | [字体](../crates/helixdraw-ir/tests/fonts.rs) | [锚点与墨迹](../crates/helixdraw-geometry/tests/bounds.rs) |
| 拐点处的切线、曲线长度和箭头落点 | [路径](../crates/helixdraw-geometry/tests/paths.rs)、[箭头](../crates/helixdraw-geometry/tests/arrowheads.rs) | [曲线上的箭头和标记](../tests/arrows.rs) |
| 下标、分式横线、行间距和换行 | [公式量度](../crates/helixdraw-typeset/tests/metrics.rs)、[文字片段](../crates/helixdraw-typeset/tests/fragment.rs) | [表格混排](../tests/table.rs)、[旋转公式的外框](../tests/drawing.rs) |
| 渐变、图案、蒙版和裁剪 | [SVG 定义](../crates/helixdraw-render/src/svg/mod.rs)、[矢量输出](../crates/helixdraw-render/tests/vector.rs) | [两个裁剪面板和外部标签](../tests/scene.rs) |
| 字形嵌入、整图说明和页面资源 | [SVG](../crates/helixdraw-render/tests/svg.rs)、[PDF](../crates/helixdraw-render/tests/pdf.rs) | [字形相同而原字符不同的公式](../tests/mapping.rs) |
| 翻转、插值、透明度和终端占格 | [PNG](../crates/helixdraw-render/tests/png.rs)、[终端](../crates/helixdraw-render/tests/terminal.rs) | [散点图的矢量与位图图层](../tests/scatter.rs) |

例如，怀疑字号换算影响换行时，先测排版包的量度和分行。图元定位正确但导出不同，
再测相应写出端。以下命令在仓库根目录运行。

```sh
cargo test --locked -p helixdraw-typeset --test metrics --test fragment
cargo test --locked -p helixdraw-render --all-features --test svg --test vector --test pdf
cargo test --locked -p helixdraw-render --all-features --test png --test terminal
```

### 用独立程序核对写出结果

[跨格式测试](../crates/helixdraw-render/tests/viewers.rs)把同一页图元写成 PNG、SVG 和 PDF。
普通全特性测试检查原生 PNG。装有 Firefox 和 Poppler 的 `pdftoppm`、`pdftotext` 时，在 Linux 上运行下面的命令，
确认两个用例都通过。CI 在 Linux 上单独运行这一组。

```sh
cargo test --locked -p helixdraw-render --features png --test viewers -- --include-ignored
```

Firefox 以无头模式打开文字转轮廓的 SVG。Poppler 把 PDF 渲染到同样的 240 × 160 像素，并从 PDF 提取 `Helix`。
三份位图在相同的 11 个位置检查渐变、裁剪、透明组、箭头和圆的颜色，单通道允许相差 6 级。
字形边缘受抗锯齿影响，比较的是文字墨迹的四条边与原生 PNG 的差距，每条边允许相差 2 像素。

测试失败时，日志中的 `Viewer outputs` 指向保留样本的目录。CI 仅收集其中的 SVG、PDF 和 PNG，保留七天。
若 Firefox 由 Snap 安装，请确认它能读取 Cargo 的 `target/tmp/` 并在其中写入截屏。

### 查看未覆盖的代码

本机装有 `cargo-llvm-cov` 和当前工具链的 `llvm-tools-preview` 时，可在仓库根目录查找还没执行到的行。

```sh
cargo llvm-cov --locked --workspace --all-features --show-missing-lines
```

核对清单中是否包含四个子包。只运行根包会漏掉子包自己的测试，未启用 `png` 则不会编译位图和终端写出端。
对比两次修改时，用相同的工具链和特性，在两个版本上分别运行下面的命令，各自保存报告。

```sh
cargo llvm-cov --locked --workspace --all-features --json --summary-only --output-path target/coverage.json
python3 tools/coverage_summary.py target/coverage.json
cargo llvm-cov report --locked -p 'helixdraw*' --html --output-dir target/coverage
```

`data[0].files` 列出各文件，`data[0].totals.lines` 给出汇总。用 `count - covered` 比较未覆盖的行数。
汇总脚本只统计各包 `src/` 下的行，任何一个包缺少数据都会报错。
`report` 复用上一步的采样结果。保留 `-p 'helixdraw*'`，否则在根目录生成的 `target/coverage/html/index.html` 只列出根包。

`src/` 里的内联单测也计入总行数。新增单测后，可以对照具体文件的未覆盖行，检查是否执行了目标代码。行覆盖率看不出同一行中的条件是否都试过。
覆盖率采样不运行文档示例，示例按[下一节](#文档示例)单独核对。

### 文档示例

四个子包各用自己的 `README.md` 生成包首页。根包的 API 首页包含[面积示例](../examples/area.rs)。
根包还会测试[首页](../README.md)和四篇使用说明中的 Rust 代码块。
[位图图层与终端预览](RASTER.md)的代码需要 `png` 特性。只核对文档示例时运行以下命令。

```sh
cargo test --locked --workspace --all-features --doc
```

根包的每篇说明各占一个测试模块，失败信息直接给出 Markdown 文件名和代码块行号。
例如，`cargo test --locked -p helixdraw --doc guides::typesetting` 只运行排版说明中的示例。

### 本地浏览手册

在仓库根目录运行以下命令。第一条需要 Python 3.11 或更新版本，第二条仅用于本机预览。

```sh
python3 tools/pages.py
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/pages
```

可用浏览器访问 `http://127.0.0.1:8000/`，也可直接读取 `target/pages/index.html`。
[构建脚本](../tools/pages.py)用 rustdoc 渲染 Markdown，首页插图来自[圆面积示例](../examples/area.rs)。
手册的 `Rust API` 链接打开五个包的索引，包名和用途来自各自的 `Cargo.toml`。点击包名可查看本地 API 和源码。
脚本按[包的依赖关系](../tools/check_features.py)逐包运行 `cargo doc`。例如，先生成 `helixdraw-ir` 的页面，
再生成 `helixdraw-geometry` 的页面，重导出的 `Seg` 才能链接到 `Item::Path` 的定义。
手册正文中指向仓库文件、许可和项目目录的链接会打开 GitHub。

新增手册页面时在脚本的 `GUIDES` 中登记文件名和导航文字。
脚本检查手册和 API 中的本地文件、章节锚点、重导出跳转与源码行号范围。
链接中残留 `crate::Item::Path` 这类 Rust 路径时，脚本报错并保留上一次生成的 `target/pages/`。
构建失败时检查报错中的来源页和目标，尤其是改名的小节标题。外部网站的可访问性不在检查范围内。

### GitHub Pages

首次启用时，在 `wang-q/helixdraw` 的 Settings → Pages 中将 Source 选为 GitHub Actions，
再到 Actions → Pages，选 `main` 手动运行一次。站点启用后，推送到 `main` 会自动更新。
其他仓库和分支不执行部署任务。站点地址见部署任务的环境链接。

构建与部署使用同一份站点归档。部署失败时，如果归档仍在，可以只重跑失败的任务。
归档过期后重跑整个工作流。文档部署不会上传 Rust 包。

## 归档与版本

五个包共用 `[workspace.package].version`。根清单的 `[workspace.dependencies]` 用精确版本引用同批子包。
变更记在 [CHANGELOG.md](../CHANGELOG.md) 的 `Unreleased`。维护者确定版本时一并核对四条版本要求和
`Cargo.lock`。[release.toml](../release.toml) 关闭了 cargo-release 的上传步骤，构建工作流也不上传包。

在干净的工作区运行下列命令。单独核对归档时，第一条命令也会备齐可选特性的依赖。

```sh
cargo fetch --locked
cargo package --locked --workspace
python3 tools/check_packages.py
```

[归档检查](../tools/check_packages.py)需要 Python 3.11.4 或更新版本。它在临时目录解开五份 `.crate`，逐一核对许可、声明及字体文件。
脚本按路径和内容比较各包 `src/`、`tests/` 和 `examples/` 中的 Rust 文件，
以及 `README.md`、`docs/` 中的 Markdown 文件和 `tests/fixtures/` 下的全部测试素材。
脚本还会比较每个包的 `Cargo.toml.orig`、仓库清单和更新记录，并用归档里的 `Cargo.lock` 核对同批依赖包的 SHA-256。
打包失败后，原目录可能仍有上一次的同版本归档。遇到内容或校验值不一致时，重新打包整个工作区。

Cargo 打包时把工作区路径改为注册表版本。脚本只在解压目录中用 `[patch.crates-io]` 指回同批解开的四个子包，
复制原有锁文件，再离线运行全特性测试。

随后为五个包各建一个工作区外的调用项目。脚本把五个 README 和四篇指南中的每个
Rust 代码块原样保存成独立程序，逐一运行。根包示例只依赖 `helixdraw`，仅位图和终端示例
启用 `helixdraw/png`。排版示例依赖 `helixdraw-typeset` 和 `helixdraw-ir`，其余子包示例只依赖各自的包。
这样可以发现读者复制代码时会碰到的缺失导入、隐藏行和特性依赖。

同一版本反复打包时，若工作区测试通过，归档验证却找不到刚增加的接口，检查 Cargo 正在编译的子包。
Cargo 可能复用同一临时注册表先前解开的源码。把 `CARGO_TARGET_DIR` 指向一个新的空目录，
在同一环境中重新运行上面两条命令。

## 发布与恢复

五个包共用一个版本和一个 `vX.Y.Z` 标签。维护者在干净的 `main` 上完成[本地核对](#本地核对)和
[归档检查](#归档与版本)，用 `cargo-release` 提交并推送版本标签。
[发布工作流](../.github/workflows/publish.yml)从标签提交上传五个包，逐包验证后创建 GitHub Release。

### 发布权限

在 [GitHub Environments](https://github.com/wang-q/helixdraw/settings/environments) 核对
`crates-io` 环境，只允许类型为 `Tag` 的 `v*`。五个包各有一条
[Trusted Publishing](https://crates.io/docs/trusted-publishing) 配置。
在 [helixdraw](https://crates.io/crates/helixdraw/settings)、
[helixdraw-ir](https://crates.io/crates/helixdraw-ir/settings)、
[helixdraw-geometry](https://crates.io/crates/helixdraw-geometry/settings)、
[helixdraw-typeset](https://crates.io/crates/helixdraw-typeset/settings) 和
[helixdraw-render](https://crates.io/crates/helixdraw-render/settings) 的设置中，
仓库均填 `wang-q/helixdraw`，工作流文件名填 `publish.yml`，环境填 `crates-io`。

只有上传任务申请 `id-token: write`。同一份短期凭据可上传这五个包，无需在 GitHub 保存本机令牌。
修改仓库名、工作流文件名或环境名时，逐包核对授权。

### 确定版本和标签

先预演版本变更。下面以 `minor` 为例，后续发布可按实际变更改用 `patch` 或指定版本号。

```sh
cargo release --workspace minor
```

核对五个包的新版本、四条精确依赖、更新记录和待推送的唯一标签。
预演中可能出现 `Publishing` 汇总行，可用 `cargo release config` 确认 `publish = false`。
维护者确认后，使用相同的版本参数执行。此步更新清单、锁文件和更新记录，提交并推送分支与标签。

```sh
cargo release --workspace minor --execute
```

在发布提交上确认远端标签。带注释的标签以末尾有 `^{}` 的那行与 `HEAD` 比对。

```sh
tag=$(git describe --tags --exact-match --match 'v[0-9]*' HEAD)
git rev-parse HEAD
git ls-remote --exit-code --tags origin "refs/tags/$tag" "refs/tags/$tag^{}"
```

若推送中断，先核对本地提交、标签和远端状态。确认只缺推送时，用 `git push --atomic origin main "$tag"`
补齐。若同名标签指向不同提交，先排查差异，保留原标签。

### 上传与核对

在 [Actions](https://github.com/wang-q/helixdraw/actions/workflows/publish.yml) 查看同一标签的三个任务。

| 任务 | 执行内容 |
| --- | --- |
| `verify` | 运行发布脚本测试和工作区全特性测试，打包五个 crate，完成[归档检查](#归档与版本)、解包测试和独立调用项目验证 |
| `publish` | 核对当前远端标签、工作区版本、精确依赖和更新记录，检查已有归档。只在有缺失版本时认证，按依赖顺序上传缺少的包 |
| `release` | 等待索引同步，核对五份归档，用该版本的更新记录创建 GitHub Release。已存在的说明保持原样 |

`verify` 在标签提交上独立运行。归档内容不全或示例运行失败时，`publish` 不会启动，也不会申请上传凭据。

在原标签的干净工作区，可用 Python 3.11 或更新版本和 `curl` 运行同一份[只读检查](../tools/release.py)。
`tag` 沿用[确定版本和标签](#确定版本和标签)时取得的值。

```sh
python3 -B tools/release.py "$tag" --probe
python3 -B tools/release.py "$tag"
```

第一条命令列出待上传的包。例如，前三个子包已上传时，输出包含
`packages=helixdraw-render helixdraw`。五个包齐全时输出 `publish=false`。
第二条命令要求五个包都已发布且未撤回，按索引中的 SHA-256 验证归档，核对包名、版本、
仓库路径和干净提交号。全部通过后才输出发布说明。

### 上传中断时

网络中断或注册表暂时不可用时，保留原提交和标签。在原运行中选择 `Re-run failed jobs`。
`publish` 会重新检查五个包。若服务器已收到全部上传，重跑会跳过认证和上传。
只有 `release` 失败时，重跑该任务即可。若没有可重跑的记录，可从原标签手动启动。

```sh
gh workflow run publish.yml --ref "$tag"
```

手动启动使用标签中的工作流。旧标签不会获得新版流程。
索引读取失败、标签移动、版本已撤回、校验值或提交号不符时，工作流停止。先核对原标签和注册表，
不要移动标签或覆盖已发布的包。若源码需要修改，由维护者确定新版本。

## 字体

[内置字体](../crates/helixdraw-ir/assets/fonts)随 `helixdraw-ir` 分发。
顶层的 12 份正文字体子集覆盖可打印 ASCII。`math/` 中的 20 份数学字体保留原文件和许可。
更新字体时核对字宽、轮廓、嵌入名称和许可。排版与写出端共用这份资源。

写出包还随测试分发一个 [CFF 轮廓的 OpenType 字体子集](../crates/helixdraw-render/tests/fixtures/README.md)。
它只含 `Hello` 用到的四个不同字母，供 SVG 和 PDF 测试覆盖另一种轮廓格式。
字体的来源、改名步骤和许可保存在同一目录。它不参与正文或公式排版。

[字体脚本](../tools/make_font_subset.py)的 `--list` 只用 Python 标准库，列出目标名、字重和来源，不下载也不写入字体。
重切时需要 fontTools。核对脚本中 Liberation Mono 和 Noto 的本机路径后，
可按不带 `.ttf` 的文件名重切一份。Arimo 和 Tinos 的来源文件首次使用时缓存于 `out/fonts/`。

```sh
python3 tools/make_font_subset.py --list
python3 tools/make_font_subset.py HxsMono-ascii
```

脚本先在临时目录生成选中的所有子集，检查 95 个可打印 ASCII 字符的字形映射和字宽记录。
源文件缺失、缺字或生成失败时，原有子集保持不变。全部通过后逐个替换目标文件。
重切后按[归档与版本](#归档与版本)核对随包文件。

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
