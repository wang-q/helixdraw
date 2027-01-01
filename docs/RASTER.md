# 位图图层与终端预览

启用 `png` 特性后，可以输出透明 PNG，把局部位图插进 SVG 或 PDF，也可以把一页图稿画成终端字符。
在[绘图示例项目](DRAWING.md)中启用这个特性，下面两段代码可分别放在 `src/main.rs`，用 `cargo run` 运行。

```sh
cargo add helixdraw --path ../helixdraw --features png
```

## 在热图上叠放文字

原始数据左格蓝、右格红。两格各占 40 × 40 个逻辑像素。左格上的 A 属于图稿，
色块单独存在 `Raster` 里。输出两倍 PNG 时两者一起放大，得到 160 × 80 像素。
写[打印用 SVG 或 PDF](OUTPUT.md)时只嵌入两格的位图，文字仍可选取。

```rust
use helixdraw::{
    ir::{
        Anchor, Bounds, Drawing, Item, P, Rgba,
        font::{Cut, Face, Font},
    },
    render::{pdf, png::{self, Layer, Raster}, svg},
};

fn main() -> Result<(), String> {
    let bounds = Bounds { min: P::new(0., 0.), max: P::new(80., 40.) };
    let pixels = [28, 87, 155, 255, 196, 60, 48, 255];
    let colors = Raster::from_rgba(bounds, 2, 1, &pixels)?;
    let items = [Item::Text {
        pos: P::new(20., 20.),
        text: "A".into(),
        size: 16.,
        face: Face::Ui,
        cut: Cut::Plain,
        anchor: Anchor::Center,
        color: Rgba::rgb(1., 1., 1.),
        rotate: 0.,
        text_length: None,
    }];
    let page = Drawing { items: &items, bounds, font: Font::builtin() };

    let layers = [Layer::Image(&colors), Layer::Items(page.items)];
    let bitmap = png::render(page, 2, &layers)?;
    let width = u32::from_be_bytes(bitmap[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bitmap[20..24].try_into().unwrap());
    assert_eq!((width, height), (160, 80));

    let images = [(0, &colors)];
    let xml = svg::to_print_svg_with_subsets(page, &images)?;
    let document = pdf::to_pdf_with_rasters(page, &images)?;
    assert!(xml.find("<image").unwrap() < xml.find("<text").unwrap());
    assert!(document.starts_with(b"%PDF-"));
    println!("{} bytes of PNG", bitmap.len());
    Ok(())
}
```

把 `bitmap`、`xml` 或 `document` 交给 `std::fs::write` 即可保存。PNG 的文件头中，
从下标 16 开始的两个大端整数分别是宽和高。画框的宽、高各自乘以正整数倍率后向上取整。
输出画布和输入位图各自最多容纳 `64 × 1024 × 1024` 个像素。

`png::to_png(page, 2)?` 直接绘制 `page.items`。上面的 `png::render` 从 `page` 取画框和字体，
只按 `layers` 的顺序从后向前绘制。省去 `Layer::Items(page.items)` 就只剩色块。
可以用 `Layer::Group` 将一组图层合成后统一调整透明度。要在多页中反复使用同一片密集散点，
可用 `Layer::Points` 组织圆心，再用 `png::rasterize(page.font, bounds, 2, &layers)?` 生成可复用的 `Raster`。

SVG 和 PDF 会自动写出所有图元。`images` 中的下标指出位图插在第几个顶层图元之前。
`0` 让 A 盖住蓝色格子，`page.items.len()` 把位图盖在 A 上，更大的下标会报错。
同一个下标的位图按传入次序绘制。多页 PDF 在各页的 `PdfPage::images` 字段指定图层。

`from_rgba` 接收从上到下排列的像素行，每个像素依次用红、绿、蓝、透明度四个字节表示，
颜色通道不预乘透明度。默认用最近邻取样，`interpolate(true)` 使 PNG 改用双线性插值，
SVG 和 PDF 则请求阅读器插值。`place(degrees, flip_x, flip_y, clip)?` 先翻转，
再绕图像中心逆时针旋转，裁剪框保留在页面坐标中。再次调用 `place` 会替换上次的放置方式。
[位图测试](../crates/helixdraw-render/tests/png.rs)解码 PNG，核对旋转前后两种颜色的位置。

## 预览线条与标签

终端按列和行分格，每格覆盖横向 2 点、纵向 4 点。这个例子把两条直线放在 8 列 3 行的格子里，
交点位于第二行第四列。只要图元适合线框字符，转角和交点可以直接表示。

```rust
use helixdraw::{
    ir::{Bounds, Drawing, Item, P, Rgba, Style, font::Font},
    render::terminal::{self, Options},
};

fn main() -> Result<(), String> {
    let line = |a, b| Item::Line {
        pts: vec![a, b],
        closed: false,
        style: Style { stroke: Some(Rgba::rgb(0.1, 0.5, 0.6)), ..Style::default() },
    };
    let items = [
        line(P::new(0., 6.), P::new(15., 6.)),
        line(P::new(7., 0.), P::new(7., 12.)),
    ];
    let page = Drawing {
        items: &items,
        bounds: Bounds { min: P::new(0., 0.), max: P::new(16., 12.) },
        font: Font::builtin(),
    };
    let opt = Options { cols: 8, rows: 3, ..Options::default() };
    let preview = terminal::render(page, &opt)?;
    assert_eq!(preview.lines().nth(1), Some("───┼────"));
    print!("{preview}");
    Ok(())
}
```

默认 80 列、24 行，行列数都要大于零，总格数不超过 `1024 × 1024`。
`ascii: true` 限制为 ASCII，`color: true` 加入终端颜色转义序列。
斜线和渐隐线等几何图元使用点阵。文字按显示宽度占格，字号大于零的可见标签只支持水平和正负 90° 方向。
竖排时每行放一个正立字符，宽字符要占两列。遇到碰撞可以增加行列数，或在图稿里分开标签。

[终端写出端](../crates/helixdraw-render/tests/terminal.rs)会拒绝公式、组内或裁剪内的可见标签，
也会拒绝当前字符集无法显示的标签。保留这些内容时可用 PNG 预览。
