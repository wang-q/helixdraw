# 从坐标到图稿

图元用逻辑像素，横坐标向右增大，纵坐标向上增大。画框可以跨过原点。
各写出端负责把图稿坐标换成目标格式的坐标，传入 SVG 和 PDF 的点完全相同。

[画圆](../README.md#draw-a-disk)只用一个图元。下面的例子在一条折线上标出路程中点。
在 `helixdraw/` 的上一级目录建一个相邻的 Rust 项目。

```sh
cargo new midpoint
cd midpoint
cargo add helixdraw --path ../helixdraw
```

## 沿路径取点

折线先向右走 120 像素，再向上走 40 像素。走完一半路程时，圆心在 `(80, 0)`。
把折线放在图元列表的前面，后画的圆会盖住它中间的一小段。
把下面的代码存为 `midpoint/src/main.rs`，在 `midpoint/` 中运行 `cargo run --quiet > midpoint.svg`。

```rust
use helixdraw::{
    geometry::{bounds_of, geom},
    ir::{Drawing, Item, P, Paint, Rgba, Style, font::Font},
    render::svg,
};

fn main() -> Result<(), String> {
    let route = Item::Line {
        pts: vec![P::new(0., 0.), P::new(120., 0.), P::new(120., 40.)],
        closed: false,
        style: Style {
            stroke: Some(Rgba::rgb(0.15, 0.43, 0.56)),
            width: 3.,
            ..Style::default()
        },
    };
    let path = geom::resolve(&route).ok_or("Expected a path")?;
    let mid = geom::at(&path, 0.5).ok_or("Expected a non-empty path")?;
    assert_eq!(mid.p, P::new(80., 0.));

    let dot = Item::Circle {
        center: mid.p,
        r: 5.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(0.86, 0.35, 0.23))),
            ..Style::default()
        },
    };
    let items = [route, dot];
    let font = Font::builtin();
    let bounds = bounds_of(&items, font).ok_or("Empty drawing")?.grow(8.);
    assert_eq!(bounds.min.y, -13.);
    let page = Drawing { items: &items, bounds, font };
    let xml = svg::to_svg_with_options(page, Default::default())?;
    print!("{}", svg::with_alt(xml, "A dot halfway along a bent line.")?);
    Ok(())
}
```

`Style::default()` 的线宽是 1，描边和填充都为空。折线指定 `stroke`，圆指定 `fill`。
`Rgba::rgb` 的三个分量取 0 至 1。背景留空就能得到透明的 SVG。
圆的下缘在纵坐标 −5，`grow(8.)` 再给四边各留 8 像素，画框下缘因而在 −13。

`geom::resolve` 取得可量长的路径。文字、公式和单点没有这样的路径。
`geom::at` 按总长的比例取点，`geom::at_distance` 按像素取点。两者都返回位置和单位切向量。
在同一条路径上连续取点时，`geom::PathSampler::new(&path)` 可以复用各段的累计长度。
有限的越界距离落在端点，零长度路径或非有限参数得到 `None`。
闭合路径的总长包含返回起点的一段。多段路径之间抬笔移动的距离不计入总长。

## 从数据范围映射到画框

数据的横坐标从 0 到 3，纵坐标从 0 到 2。目标矩形宽 120、高 40，
所以横向每单位占 40 像素，纵向每单位占 20 像素。把下例单独放在 `src/main.rs` 中运行，
所得路径与上一例的折线形状相同，起点移到 `(10, 5)`。

```rust
use helixdraw::{
    geometry::geom::{transform_path, viewport},
    ir::{Bounds, P, Seg, Subpath},
};

fn main() -> Result<(), String> {
    let data = Bounds { min: P::new(0., 0.), max: P::new(3., 2.) };
    let frame = Bounds { min: P::new(10., 5.), max: P::new(130., 45.) };
    let input = Subpath::new(
        data.min,
        vec![Seg::Line(P::new(3., 0.)), Seg::Line(data.max)],
        false,
    );
    let output = transform_path(&input, viewport(data, frame)?)?;
    assert_eq!(output.start, frame.min);
    assert_eq!(output.segs, [Seg::Line(P::new(130., 5.)), Seg::Line(frame.max)]);
    assert!(viewport(Bounds::ORIGIN, frame).is_err());
    Ok(())
}
```

`viewport` 要求两个矩形的宽高都为正。`transform_path` 同时移动端点和控制点。
把 `output` 放进 `Item::Path` 的 `subpaths`，再用 `style` 指定以像素为单位的线宽。
横纵比例不同时，在变换后的路径上量取图中的路程中点。

## 把箭尖放在指定坐标

手工构造带箭头的 `Item::Line` 时，`pts` 记录线身的起点和终点。写出端从线身的端点向外放置箭头。
如果要把箭尖放在 `(100, 0)`，先用 `tips::shortening` 算出两端各要给箭头留多长的距离。

```rust
use helixdraw::{
    geometry::{bounds_of, tips},
    ir::{Arrow, Drawing, Item, P, Rgba, Style, font::Font},
    render::svg,
};

fn main() -> Result<(), String> {
    let style = Style {
        stroke: Some(Rgba::rgb(0.15, 0.43, 0.56)),
        width: 2.,
        arrow: Arrow::End,
        ..Style::default()
    };
    let (start, end) = tips::shortening(&style.heads, style.arrow, style.width);
    let items = [Item::Line {
        pts: vec![P::new(start, 0.), P::new(100. - end, 0.)],
        closed: false,
        style,
    }];
    let font = Font::builtin();
    let ink = bounds_of(&items, font).ok_or("Empty arrow")?;
    assert!((ink.max.x - 100.).abs() < 1e-4);
    let page = Drawing { items: &items, bounds: ink.grow(4.), font };
    print!("{}", svg::to_svg_with_options(page, Default::default())?);
    Ok(())
}
```

这里的直线朝右，直接从终点的横坐标减去 `end`。线宽为 2 时，默认箭头全长为 10，
线身伸入箭头内部，所以 `end` 小于 10。用整个箭头的长度回退会改变箭尖的位置。
改为 `Arrow::Both` 时，`start` 也会大于零。斜线要沿直线方向量这两个距离。
如果从前端拿到的图元已经缩短过线身，直接量框和写出，重复缩短会让箭尖提前。

[描边测试](../crates/helixdraw-render/tests/drawing.rs)还核对一种情况。把 `stroke` 设为 `None` 时，
线身消失，箭头仍然参与量框。此时上例的图形只占横坐标 90 到 100 之间的范围。

## 量框与裁剪

| 要达到的结果 | 做法 |
| --- | --- |
| 让画框随图元变化 | 用 `bounds_of(&items, font)`，需要留白再调用 `grow`。没有可量的图元时返回 `None` |
| 让多页图稿尺寸一致 | 给所有 `Drawing` 传相同的 `bounds`。改变画框不会缩放图元 |
| 把曲线限制在绘图区，图注仍在框外 | 用 `Item::Clip` 包住曲线，另放一个同层的图注。裁剪组按裁剪区域的几何范围量框 |
| 分清空图元和无法量算的坐标 | 对每个顶层图元调用 `geometry::bounds::checked_item_bounds`。前者得到 `Ok(None)`，无效几何得到 `Err` |

`Drawing` 借用图元切片和字体。可以在同一作用域反复把它传给写出端。
需要跨函数保存图稿时，保留拥有图元的 `Vec<Item>`、字体和画框，写出时再借用。
[裁剪示例](../tests/scene.rs)用同一画框核对屏幕、打印和终端尺寸。
[面积示例](../examples/area.rs)还在图形旁加了一行文字和公式。
包之间的依赖见[架构](ARCHITECTURE.md)。
