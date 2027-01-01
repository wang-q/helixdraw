# 把一页图稿写成 SVG、HTML 和 PDF

`Drawing` 保存画框，借用图元和字体。写出函数接收这个可复制的视图，返回字符串或字节。
同一个视图可以写出多次。区域、图元次序和字体不变时，转换格式无需重新排版。

## 同时生成网页和多页文档

这个例子给同一行文字留两种宽度的画框。网页用带替代文字的 SVG，
PDF 第一页沿用网页画框，第二页左右各多留 30 个逻辑像素。两页共用字体子集。
在[绘图示例项目](DRAWING.md)中把代码放到 `src/main.rs`，运行 `cargo run --quiet > label.html`。

```rust
use helixdraw::{
    ir::{
        Anchor, Bounds, Drawing, Item, P, Rgba,
        font::{Cut, Face, Font},
    },
    render::{pdf::{self, PdfMetadata, PdfPage}, svg},
};

fn main() -> Result<(), String> {
    let items = [Item::Text {
        text: "A & B".into(),
        pos: P::new(0., 0.),
        anchor: Anchor::Center,
        size: 16.,
        face: Face::Ui,
        cut: Cut::Plain,
        color: Rgba::rgb(0.16, 0.44, 0.51),
        rotate: 0.,
        text_length: None,
    }];
    let frame = |half: f32| Drawing {
        items: &items,
        bounds: Bounds { min: P::new(-half, -30.), max: P::new(half, 30.) },
        font: Font::builtin(),
    };
    let narrow = frame(60.);
    let wide = frame(90.);
    let html = svg::to_html_with_subsets(narrow, "Sample labels")?;
    let named = svg::with_alt(html, "Samples A & B")?;
    assert!(named.contains(r#"aria-label="Samples A &amp; B""#));

    let mut pages = [PdfPage::new(narrow), PdfPage::new(wide)];
    pages[0].alt = Some("Samples A and B");
    pages[1].alt = Some("Samples A and B with wider margins");
    let info = PdfMetadata { title: Some("Sample labels"), ..Default::default() };
    let bytes = pdf::to_pdf_document(&pages, info)?;
    assert!(bytes.starts_with(b"%PDF-"));
    print!("{named}");
    Ok(())
}
```

`named` 可以直接作为 HTML 响应。把 `bytes` 交给 `std::fs::write("labels.pdf", bytes)`
即可保存 PDF。只写一页用 `pdf::to_pdf(narrow)?`。多页都无需单独说明和位图时，
用 `pdf::to_pdf_pages(&[narrow, wide])?`。空页列表、宽高不为正的页面和只含空白的替代文字都会报错。

PDF 每厘米对应 60 个逻辑像素，第一页是 20 毫米 × 10 毫米，第二页是 30 毫米 × 10 毫米。
换算为 PDF 点时，每个逻辑像素乘 `72 / (2.54 × 60)`。
普通 SVG 保留逻辑尺寸，最小宽高各为 1，网页可以再次缩放。
`to_html_with_subsets` 给外层页面设置背景。要由宿主控制背景，用独立 SVG 并在宿主页面中嵌入。

## 选择 SVG 的文字形式

下表都以 `helixdraw::render::svg` 为入口。`page` 是 `Drawing`。

| 用途 | 调用 | 文字和字体 |
| --- | --- | --- |
| 依靠阅读端字体显示 | `to_svg_with_options(page, Default::default())?` | 保留 `<text>`，由阅读端按字族选择字体 |
| 保留可选文字并缩小文件 | `to_svg_with_subsets(page)?` | 嵌入用到的 TrueType 字形，要求字体允许取子集 |
| 随图附带用到的整份字体 | `to_svg_with_fonts(page)?` | 按文件去重，保留文字 |
| 固定字形轮廓 | `to_svg_with_options(page, SvgOptions { outline_text: true })?` | 文字转为路径，不能再按文字选取 |

对应的 HTML 函数把 `to_svg` 换成 `to_html`，在 `page` 后给出窗口标题。
文字形式选项作用于普通文字。数学公式沿用[已经排好的部件](TYPESETTING.md)。
字体子集、轮廓和 PDF 都需要实际字形，默认 SVG 能显示的字符仍可能在这些入口报缺字。
PDF 的等宽正文使用 Courier，只接受 ASCII。其他正文支持 TrueType 和 CFF 轮廓。
如果指定的 OpenType 字体使用 CFF 轮廓，SVG 可用整份嵌入或转轮廓。取子集会报错，
[字体测试](../crates/helixdraw-render/tests/svg.rs)用同一个 `Hello` 标签比较这三种情况。

`to_svg` 和 `to_html` 是已核对图稿的简写，遇到非法 XML 字符或无效几何等错误会 panic。
外部输入优先用返回 `Result` 的函数。`ir::check_text` 可以在构造标签时提前检查 XML 字符。
网页标题和整图说明分别给出，传原始字符串，由写出端完成转义。`with_alt` 只接受本库生成且尚未标注的 SVG 或 HTML。

## 让图元指回原文

交互页面可把原文位置单独传给 `to_svg_with_source_map`。下面把第 7 行产生的圆放进第 5 行开始的透明度组。
普通导出不含来源属性。缺少组内条目时，写出端会报错。

```rust
use helixdraw::{
    ir::{Bounds, Drawing, Item, P, Paint, Rgba, SourceOrigin, Style, font::Font},
    render::svg,
};

fn main() -> Result<(), String> {
    let dot = Item::Circle {
        center: P::new(0., 0.), r: 5.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(0.1, 0.4, 0.5))),
            ..Style::default()
        },
    };
    let items = [Item::Opacity {
        opacity: 0.6, items: vec![dot], excluded: vec![],
    }];
    let page = Drawing {
        items: &items, bounds: Bounds::ORIGIN.grow(8.), font: Font::builtin(),
    };
    let mut origins = [SourceOrigin::leaf(5, None)];
    assert!(svg::to_svg_with_source_map(page, &origins).is_err());
    origins[0].children.push(SourceOrigin::leaf(7, None));
    let xml = svg::to_svg_with_source_map(page, &origins)?;
    assert!(xml.contains(r#"data-hxs-line="7""#));
    assert!(!svg::to_svg(page).contains("data-hxs-line"));
    Ok(())
}
```

顶层来源与顶层图元按顺序一一对应。`Clip` 和 `Opacity` 的 `children` 对应各自的 `items`，
裁剪区域本身无需额外条目。行号和循环副本号都从 1 开始。
重排图元时同时重排来源。重复使用同一个图形时，可以在 `SourceOrigin` 的 `usepic` 字段另记调用位置。
[嵌套组测试](../crates/helixdraw-render/tests/svg.rs)同时核对定义和调用的行号。
