# HelixDraw 使用手册

用 Rust 构造路径、文字和公式，排好位置后把整页图稿写成 SVG、HTML、PDF 或 PNG。
如果输入是 TeX，先在调用方解析成公式节点。HelixDraw 本身只负责排版和绘制。

## 运行第一张图

用 Rust 1.97.1 或更高版本运行[圆面积示例](../examples/area.rs)。示例使用随包字体，无需安装 TeX。

```sh
git clone https://github.com/wang-q/helixdraw.git
cd helixdraw
mkdir -p out
cargo run --locked --example area > out/area.svg
```

圆的半径为 28 个逻辑像素，右侧图注由普通文字 `Area = ` 和公式 πr² 组成。
圆心和图注中线在同一高度。图注里数字 2 的位置由上标节点决定。
把图稿写成 PDF 时，圆、文字和公式都可沿用原来的位置。

要在自己的程序中试用，按[绘图指南](DRAWING.md)在本仓库旁新建项目，
将每个 Rust 代码块单独保存为 `src/main.rs`。需要 PNG 或终端预览时再[启用 `png`](RASTER.md)。

## 按任务查示例

| 要做的事 | 从这里开始 |
| --- | --- |
| 在折线上标出路程中点，或把数据坐标映到指定区域 | [沿路径取点](DRAWING.md#沿路径取点) · [坐标映射](DRAWING.md#从数据范围映射到画框) |
| 让箭尖对准坐标，保留图形四周的空白 | [箭头](DRAWING.md#把箭尖放在指定坐标) · [量框与裁剪](DRAWING.md#量框与裁剪) |
| 同一公式试排多个字号，和普通文字共用一条基线 | [公式量度](TYPESETTING.md#同一个公式排两种字号) · [三种坐标](TYPESETTING.md#三种坐标) |
| 给图注分行，按列对齐数字，检查中文缺字 | [分行](TYPESETTING.md#给图注分行) · [表格](TYPESETTING.md#让一列数字靠右对齐) · [字体](TYPESETTING.md#字宽字形和画框) |
| 导出多页 PDF，嵌入字体，记录图元对应的原文 | [网页和 PDF](OUTPUT.md#同时生成网页和多页文档) · [SVG 字形](OUTPUT.md#选择-svg-的文字形式) · [来源映射](OUTPUT.md#让图元指回原文) |
| 在热图上叠放可选取的文字，或在终端查看线条 | [位图图层](RASTER.md#在热图上叠放文字) · [终端预览](RASTER.md#预览线条与标签) |

## 选择调用入口

[根包](../README.md)重导出全部四个模块。只使用其中一部分功能时，可按[包的分工](ARCHITECTURE.md#包的分工)
选择子包。各包首页都有可运行的 Rust 示例。

- [helixdraw-ir](../crates/helixdraw-ir/README.md) 定义图元、颜色、字体和整页视图。
- [helixdraw-geometry](../crates/helixdraw-geometry/README.md) 对路径取点，计算绘制范围。
- [helixdraw-typeset](../crates/helixdraw-typeset/README.md) 把文字和公式节点排成图元。
- [helixdraw-render](../crates/helixdraw-render/README.md) 把已有图元写成文件或终端字符。

组合多个包时可对照[从片段到整页](ARCHITECTURE.md#从片段到整页)。
修改实现前，先按[维护说明](MAINTENANCE.md#按问题定位测试)找到相应的测试。
