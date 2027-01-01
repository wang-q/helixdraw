# 排文字和公式

HelixDraw 接收字面文字和已经解析的公式节点。`Part::Text("r^2")` 会排出三个字符。
要把 2 放在右上角，用 `Node::SupSub` 指定底和上标。若输入来自 TeX，解析命令、展开宏、
确定字符和报告原文位置都由调用方完成。

| 输入与用途 | 入口 | 得到什么 |
| --- | --- | --- |
| 一个已知字号的公式，交给自己的画笔 | `typeset::typeset` | `Typeset`，含以像素表示的量度和部件 |
| 同一公式要试几个字号，或放入 `Item::Math` | `typeset::prepare` | `Prepared`，即 `ir::MathLayout`，保留 em 坐标 |
| 文字、行内公式、列表和表格混排 | `typeset::fragment::typeset` | `Block`，可以量宽高、移入图稿或接到已有行中 |

下列各段可以单独放进[绘图示例项目](DRAWING.md)的 `src/main.rs`。运行 `cargo run --quiet` 检查结果。

## 同一个公式排两种字号

`MathStyle::Inline` 用于行内公式，`MathStyle::Display` 用于独立公式。
分子、分母和大型运算符的上下限位置在 `prepare` 时就已确定。切换样式要重新排版。
只改变字号可以复用排好的节点位置。

```rust
use helixdraw::{
    ir::{Anchor, Item, MathStyle, P, Rgba},
    typeset::{node::{Glyph, Mode, Node}, prepare},
};

fn main() -> Result<(), String> {
    let letter = |ch| Box::new(Node::Ord { glyph: Glyph::new(ch), mode: Mode::Math });
    let squared = Node::SupSub {
        base: Some(letter('r')),
        sup: Some(letter('2')),
        sub: None,
    };
    let color = Rgba::rgb(0.14, 0.43, 0.53);
    let style = MathStyle::Inline;
    let parts = prepare(&[squared], color, style)?;
    let small = parts.metrics(12.);
    let large = parts.metrics(24.);
    assert_eq!(large.width, 2. * small.width);
    assert!(parts.geometry_is_finite(24.));

    let pos = P::new(80., 30.);
    let anchor = Anchor::East;
    let placement = large.place(pos, anchor);
    assert_eq!(placement.bounds.max.x, 80.);
    assert_eq!(placement.origin.y, 30.);
    let item = Item::Math {
        pos, anchor, size: 24., rotate: 0., color, style,
        latex: String::new(),
        metrics: large,
        parts,
    };
    assert!(item.geometry_is_finite());
    Ok(())
}
```

`pos` 是基线上的锚点。`Anchor::West`、`Anchor::Center` 和 `Anchor::East` 分别对准字盒的左边、中间和右边。
上例把右端固定在横坐标 80，字号增大时左端向左移。`metrics` 要按实际的 `size` 从同一份 `parts` 计算。
`latex` 留给调用方保存原文，写出端直接读取 `parts` 中的字形、颜色、横线和轮廓。

### 三种坐标

| 值 | 原点 | 单位和纵坐标 |
| --- | --- | --- |
| `MathLayout::items` 中的 `MathDraw` | 公式局部画框的左上角 | em，向下增大 |
| `parts.projected(size)`、`parts.pixels(size)` | 公式基线左端 | 逻辑像素，向上增大 |
| `Item::Math` 的 `pos` | 图稿原点 | 逻辑像素，向上增大 |

自写输出端时，`projected` 同时提供字符和字体里的实际字形位置。`pixels` 给出拥有字体名和轮廓数据的部件。
用 `metrics.place(pos, anchor).origin` 把基线相对坐标移到页上。旋转时以 `placement.center` 为中心。
交给内置写出端时，保留上例的 `Item::Math` 就够了。

`typeset::typeset` 检查字号有限且非负，也检查换算成像素后有无溢出。复用 `Prepared` 时，
给外部传入的字号做同样的范围检查，再用 `geometry_is_finite(size)` 核对换算结果。
`metrics`、`pixels` 和 `Prepared::typeset` 直接做换算。
[公式量度测试](../crates/helixdraw-typeset/tests/metrics.rs)把 `F` 放在基线上，核对两个下标 `S` 和 `T` 的位置。
正文字号为 20 时，两个下标的字号都是 14，基线相同且低于 `F`。同一组测试还展示了怎样构造带分数线、根号和伸缩括号的公式。

## 给图注分行

字号和 `Options::width` 都用逻辑像素。`width: None` 采用内容宽度。
`Some(30.)` 给出 30 像素的栏宽，`Align::Right` 把各行移到栏的右边。
下面用等宽字体把每个字符的进宽固定在 6 像素。`AB CD` 恰好占满一行，`EF` 单独占第二行。

```rust
use helixdraw::{
    ir::{
        Item, Rgba,
        font::{Cut, Face, Font},
        layout::{Align, map_row_points},
    },
    typeset::fragment::{Options, Part, typeset},
};

fn main() -> Result<(), String> {
    let options = Options {
        font: Font::builtin(), face: Face::Mono, cut: Cut::Plain,
        size: 10., color: Rgba::rgb(0.1, 0.3, 0.4),
        width: Some(30.), align: Align::Right,
    };
    let block = typeset(&[Part::Text("AB CD EF")], options)?;
    assert_eq!(block.measure().width, 30.);
    let mut row = block.into_row();
    for (item, _) in &mut row.items {
        map_row_points(item, |p| p.shifted(10., 24.));
    }
    let (last, _) = row.items.last().unwrap();
    let Item::Text { text, pos, .. } = last else { panic!("Expected text") };
    assert_eq!(text, "EF");
    assert_eq!((pos.x, pos.y), (28., 12.));

    let unbreakable = Part::Mbox(vec![Part::Text("AB CD EF")]);
    assert!(typeset(&[unbreakable], options).is_err());
    Ok(())
}
```

第一行的局部基线在纵坐标 0。例中两行基线相距 12 像素，向上移 24 像素后，
第二行的基线在 12。第二行的两个字母占 12 像素，左端在横坐标 `10 + 30 − 12 = 28`。
高公式会把行距撑大。整块在纵坐标 `y` 居中时，把第一行基线放在 `y - block.measure().half`。
[面积示例](../examples/area.rs)用这个方法让文字和公式一起对准圆心。

文字后面紧接公式时，末尾空格的宽度计入公式的起点，写出的文字串可以不带这个空格。
读取行中各项的 `pos` 可以保留这段距离。[长行测试](../crates/helixdraw-typeset/tests/fragment.rs)用三种字体核对这个位置，还比较了恰好放得下和少一个像素时的分行结果。

`Part::Styled` 只改变子项的字面。`Part::Math` 的 `body` 存放公式节点，`source` 保存原文。
`Part::Mbox` 内部不折行，整块放不下时返回错误。`Part::Parbox` 可以在指定宽度内折行。
`Part::Parbox` 的 `width`、`Part::Break` 的额外行距和 `TableRow::gap` 都用 em。
[表格示例](../tests/table.rs)把文字和公式按同一列的右端对齐，按行边界给横线数目。

## 字宽、字形和画框

内置正文字体是可打印 ASCII 子集。`Font::from_bytes` 可以读入调用方的字体。
`with_bold` 和 `with_italic` 给 `Face::Ui` 增加对应字面。粗斜体优先用附带的斜体，
再用附带的粗体，两者都没有时用内置粗斜体。`Face::Serif` 和 `Face::Mono` 有各自的字体。
数学字形由公式节点和数学字体决定。

`Font::width` 累加字符进宽，不做字偶距调整。找不到进宽的非 ASCII 字符按 1 em 估算。
`font.measured(ch)` 可检查该字体是否有实际进宽。估出的宽度可用于安排位置，
写出 PDF 或文字轮廓仍需要对应字形。选择字体后，排版、[量框](DRAWING.md#量框与裁剪)和写出应使用同一份字体。

`measure().width` 用于接排下一个片段。斜体和公式的轮廓可能超出进宽，整张图用 `bounds_of` 量框。
如果只取 `render::svg::formula_fragment`，`ascent` 给出排版时预留的名义高度，
`view_box` 包住可见内容。公式有墨迹而预留高度为零时，在视口内定位基线要用
`parts.metrics(size).ascent`。两者的差异见[零高度公式](../tests/drawing.rs)。
