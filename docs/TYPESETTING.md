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

## 让一列数字靠右对齐

`Part::Tabular` 用 `columns` 给出列和竖线的次序，`rows` 逐行放入单元格。
`rules` 中的每个数表示一道行边界上画几条横线。三行有四道边界，
`[0, 1, 0, 0]` 只在表头下方画一条横线。`Baseline::Top` 让表头的文字基线落在纵坐标 0。

```rust
use helixdraw::{
    ir::{
        Anchor, Rgba,
        font::{Cut, Face, Font},
        layout::{Align, table::Column},
    },
    typeset::fragment::{Baseline, Options, Part, TableRow, typeset},
};

fn main() -> Result<(), String> {
    let font = Font::builtin();
    let column = |anchor| Column::Cell { anchor, before: None, after: None };
    let rows = [["ID", "N"], ["A", "7"], ["B", "125"]]
        .map(|[id, n]| TableRow {
            cells: vec![vec![Part::Text(id)], vec![Part::Text(n)]],
            gap: 0.,
        });
    let table = Part::Tabular {
        columns: vec![column(Anchor::West), column(Anchor::East)],
        rows: rows.into(),
        rules: &[0, 1, 0, 0],
        baseline: Baseline::Top,
    };
    let options = Options {
        font,
        face: Face::Mono,
        cut: Cut::Plain,
        size: 10.,
        color: Rgba::rgb(0., 0., 0.),
        width: None,
        align: Align::Left,
    };
    let block = typeset(&[table], options)?;
    assert_eq!(block.measure().width, 54.);
    let row = block.into_row();
    let labels: Vec<_> = row.items.iter()
        .filter_map(|(item, _)| item.text_placement(font)).collect();
    assert_eq!(labels.len(), 6);
    assert_eq!(labels[0].origin.y, 0.);
    for pair in labels.chunks_exact(2) {
        assert_eq!(pair[0].origin.x, 6.);
        assert_eq!(pair[1].origin.x + pair[1].width, 48.);
    }
    Ok(())
}
```

字号为 10 时，每个等宽字符占 6 个逻辑像素。两列最宽的格子分别是 `ID` 和 `125`，
占 12 和 18 个像素。每列左右各留 0.6 em，合计宽度为 `12 + 18 + 4 × 6 = 54`。
右侧再扣去 6 个像素，`N`、`7` 和 `125` 的右端都落在横坐标 48。

`Column::Cell` 的 `before` 和 `after` 可以分别覆盖左右留白，文字表格中这两个值用逻辑像素。
`TableRow::gap` 在行后增加间距，单位是 em。[间距测试](../crates/helixdraw-typeset/tests/fragment.rs)把字号从 10 改到 20，
0.5 em 的行后间距从 5 增到 10 个像素，显式给出的列留白保持原值。

要在两列间画实线，在两项 `Cell` 之间插入
`Column::Rule { dashed: false }`。竖线不占单元格。文字表格遇到虚线、空行、单元格多于列数
或横线边界数不符时返回错误。[表格测试](../tests/table.rs)还核对右侧同一列既有公式又有数字的情况。

## 字宽、字形和画框

内置正文字体只包含可打印的 ASCII 字符。排中文标签时，把含这些汉字的 TrueType 或 OpenType
文件读入 `Font::from_bytes`，在 `Options` 中选 `Face::Ui`。如果标签用粗体，还要用
`with_bold` 指定粗体文件。只传常规字体时，`Cut::Bold` 会选内置粗体，中文仍然缺字。

下面用内置字体的字节模拟两份输入文件，便于直接运行。接入自己的字体时，把传给 `family`
的两份字节换成 `std::fs::read` 读到的内容。`Font::from_bytes` 会复制字节，返回的字体可以独立使用。

```rust
use helixdraw::ir::font::{self, Cut, Face, Font};

fn family(regular: &[u8], bold: &[u8]) -> Result<Font, String> {
    Ok(Font::from_bytes(regular)?.with_bold(Font::from_bytes(bold)?))
}

fn main() -> Result<(), String> {
    let ui = family(font::bytes(Font::builtin()), font::bytes(Font::builtin_bold()))?;
    let bold = font::file(Face::Ui, &ui, Cut::Bold).unwrap();
    assert!(!font::is_builtin(bold));
    assert!("Area".chars().all(|ch| bold.measured(ch)));
    assert_eq!(Face::Ui.width(&ui, Cut::Bold, "Area", 12.), bold.width("Area", 12.));

    assert!(!bold.measured('面'));
    assert_eq!(bold.width("面", 12.), 12.);
    assert!(family(b"invalid", b"").is_err());
    Ok(())
}
```

`font::file` 给出实际选中的文件。例中的粗体来自调用方传入的字节，`is_builtin` 返回 `false`。
`Font::width` 累加字符进宽，不做字偶距调整。缺字时 ASCII 按 0.55 em、其他字符按 1 em 估算。
所以“面”在字号 12 时仍占 12 个逻辑像素，`measured` 返回 `false`。
[写出 PDF 或文字轮廓](OUTPUT.md#选择-svg-的文字形式)仍需要对应字形。

`with_italic` 指定斜体。粗斜体优先用附带的斜体，再用附带的粗体，两者都没有时用内置粗斜体。
`Face::Serif` 始终使用内置衬线字体。`Face::Mono` 按每字符 0.6 em 计宽，`font::file` 返回 `None`。

公式先用节点指定的数学字体。遇到数学字体未收录的汉字、假名或全角标点时，
`fragment::typeset` 从 `Options::font` 的常规字面读取进宽和轮廓。缺少轮廓时，错误中给出字符和码位。
例如，内置字体排不了公式中的“对”，错误中会有 `U+5BF9`。将含有这些字的字体交给
`Options::font`，再将同一份字体传给 `bounds_of` 和 `Drawing::font`。
SVG 和 PNG 使用该字形的轮廓，PDF 与普通正文共用字体子集，复制时保留原字符。

单独使用 `prepare` 或 `typeset::typeset` 时没有图稿字体，上述宽字符的进宽按 1 em 估算。
直接输出 `svg::formula_fragment` 也没有图稿字体。需要精确量字时，使用[片段排版](#给图注分行)并写出整张图。

`measure().width` 用于接排下一个片段。斜体和公式的轮廓可能超出进宽，整张图用 `bounds_of` 量框。
如果只取 `render::svg::formula_fragment`，`ascent` 给出排版时预留的名义高度，
`view_box` 包住可见内容。公式有墨迹而预留高度为零时，在视口内定位基线要用
`parts.metrics(size).ascent`。两者的差异见[零高度公式](../tests/drawing.rs)。
