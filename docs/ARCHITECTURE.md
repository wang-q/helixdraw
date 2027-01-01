# HelixDraw 的数据流

HelixDraw 接收已经求值的图形、文字和公式节点。调用方可以直接在 Rust 中构造这些值，
也可以先用自己的前端解析图稿。各个写出端读取同一份 `ir::Drawing`。

[画圆的例子](../README.md#draw-a-disk)只用图元、画框和写出端。
[从坐标到图稿](DRAWING.md)说明如何沿路径取点、放置箭头和量框。
[圆的面积](../examples/area.rs)还在圆的右侧排了一行带公式的文字。

## 包的分工

根包 `helixdraw` 重导出四个模块。表中的包名链接到各包的独立示例。
只用排版时可直接依赖 `helixdraw-typeset` 和 `helixdraw-ir`，后者提供字体、颜色和样式。
只导出已有图元时可使用 `helixdraw-render`，通过它重导出的 `ir` 构造页面。

| 模块 | 包 | 直接依赖的同仓库模块 | 输入和结果 |
| --- | --- | --- | --- |
| `ir` | [`helixdraw-ir`](../crates/helixdraw-ir/README.md) | 无 | 图元、样式、字体、字宽、行与表格的量度，以及整页的画框 |
| `geometry` | [`helixdraw-geometry`](../crates/helixdraw-geometry/README.md) | `ir` | 路径、箭头、坐标变换、颜色与图元的占地范围 |
| `typeset` | [`helixdraw-typeset`](../crates/helixdraw-typeset/README.md) | `ir` | 从文字、公式节点、列表和表格排出带位置的图元 |
| `render` | [`helixdraw-render`](../crates/helixdraw-render/README.md) | `ir`、`geometry` | 从整页图元生成文档、位图或终端预览 |

HXS 语句、表达式、TeX 宏的展开和错误位置由前端处理。HelixLang 把 HelixTeX 的解析结果转为
`typeset::node::Node` 和 `typeset::fragment::Part`。HelixDraw 不依赖这两个项目。

## 从片段到整页

[排文字和公式](TYPESETTING.md)给出字号换算、基线、字形和折行示例。

1. 用 `Part::Text` 放入字面文字。`Part::Math` 的 `body` 给出公式节点，`style` 区分行内和独立公式。
   `source` 只在图元中保留原文，可以为空。改变这个字段不会改变公式的外观。
2. 调用 `fragment::typeset`，用 `Options` 指定字体、字号、颜色、可用宽度和对齐方式。
   返回的 `Block` 以第一行的基线为纵坐标零点。只排公式时也可直接调用 `typeset::prepare`，
   再用 `typeset(size)` 按字号换算以 em 表示的局部几何。
3. 用 `block.measure()` 取得量度，调用 `block.into_row()` 取出各个图元及其可选的量度。
   用 `ir::layout::map_row_points` 把行内各点移到图中。面积示例把文字左端放在圆的右侧 16 像素处，
   用 `-block.measure().half` 将文字的中线移到圆心的高度。
4. 按从后到前的绘制顺序收集 `ir::Item`。坐标用逻辑像素，纵坐标向上。
   `geometry::bounds_of` 量出图元的范围，描边和箭头也计入。没有可量的图元时返回 `None`。
   `grow(8.)` 向四边各留 8 像素，也可直接指定画框。
5. 构造 `Drawing { items, bounds, font }`。它借用图元切片和字体，保存画框的值。
   排版、量框和写出使用同一份字体。更换字体后要重新排版和量框。

## 写出

[写出示例](OUTPUT.md)说明文字形式、尺寸、分页和来源映射。
[位图图层与终端预览](RASTER.md)说明如何启用 `png`、叠放图层和分配字符格。下表的 `page` 是同一个 `Drawing`，模块名相对于 `helixdraw::render`。

| 结果 | 调用 | 说明 |
| --- | --- | --- |
| SVG | `svg::to_svg_with_options(page, Default::default())?` | 默认保留普通文字，公式按已经排好的几何写出 |
| HTML | `svg::to_html_with_options(page, "Area", Default::default())?` | 页面内嵌 SVG，第二个参数是网页标题 |
| PDF | `pdf::to_pdf(page)?` | 返回单页 PDF 的字节，多页用 `pdf::to_pdf_pages` |
| PNG | `png::to_png(page, 2)?` | 需要 `png` 特性，宽高按两倍输出 |
| 终端 | `terminal::render(page, &Default::default())?` | 需要 `png` 特性，含公式时返回错误 |

需要嵌入字形子集时用 `svg::to_svg_with_subsets`。将 `SvgOptions::outline_text` 设为 `true`
可将普通文字也转换为轮廓，缺少所需字形时会报错。`svg::with_alt` 给整张图加替代文字。

交互预览可用 `svg::to_svg_with_source_map`。来源条目要与图元逐项对应，裁剪组和透明度组也要逐层对应。
保留已有的 `data-hxs-*` 属性、内嵌字体名 `HxsFont` 前缀和 `Hxs Mono` 字族名，便于已有文档继续使用。
普通 SVG 不写来源属性。

## 追踪一处版面差异

同一个公式在一个输出端偏移时，先比较 `Item::Math` 的 `pos`、`anchor`、旋转角和字号。
[公式边框测试](../tests/drawing.rs)把一条宽 0.04 em 的边框压在公式左边缘。
字号为 20 时，左侧多出 0.4 个逻辑像素。绕基线锚点逆时针旋转 90°，多出的部分落到下方。
公式的进宽不变。此时可分别核对三个结果。

- `parts.metrics(size)` 给出接排后续内容时使用的量度。
- `geometry::bounds_of` 量出包含边框和旋转在内的整页墨迹范围。
- `render::svg::formula_fragment` 给出公式局部坐标里的视口。整页写出时再应用锚点和旋转。

其他例子见[按问题定位测试](MAINTENANCE.md#按问题定位测试)。
字体来源、归档和提取历史见[维护说明](MAINTENANCE.md)。
