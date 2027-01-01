# HelixDraw

HelixDraw is a Rust library for 2D graphics and typesetting. Build a drawing
from paths, shapes, text and resolved formulas. The same drawing can be
exported as SVG, HTML, PDF or PNG, or previewed in a terminal.

The library takes Rust values. It has no HXS compiler, expression evaluator,
TeX parser, windowing system or GPU dependency.

[User guide (中文)](https://wang-q.github.io/helixdraw/) · [Rust API](https://wang-q.github.io/helixdraw/api/)

## Install

HelixDraw requires Rust 1.97.1 or later. To use a published release from
crates.io, run the following command in your Rust project.

```sh
cargo add helixdraw
```

For PNG output and terminal previews, use `cargo add helixdraw --features png`.

If the version you need is not yet on crates.io, use the development branch.

```sh
cargo add helixdraw --git https://github.com/wang-q/helixdraw.git
```

For a local checkout next to your project, use `cargo add helixdraw --path ../helixdraw`.

## Draw a disk

The coordinates are logical pixels with the y axis pointing up. The frame
below includes four pixels of padding around the ink. Both writers borrow
the same items, frame and font.

```rust
use helixdraw::{
    geometry::bounds_of,
    ir::{Drawing, Item, P, Paint, Rgba, Style, font::Font},
    render::{pdf, svg},
};

fn main() -> Result<(), String> {
    let items = [Item::Circle {
        center: P::new(0., 0.),
        r: 18.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(0.14, 0.51, 0.49))),
            ..Style::default()
        },
    }];
    let font = Font::builtin();
    let bounds = bounds_of(&items, font).ok_or("Empty drawing")?.grow(4.);
    let page = Drawing { items: &items, bounds, font };

    assert_eq!(page.size(), (44., 44.));
    assert!(svg::to_svg(page).contains("<circle"));
    assert!(pdf::to_pdf(page)?.starts_with(b"%PDF"));
    Ok(())
}
```

For a caption with an inline formula, [the area example](examples/area.rs)
constructs the nodes for πr², aligns the caption with a disk and writes
an accessible SVG to standard output. Run it from this checkout.

```sh
mkdir -p out
cargo run --locked --example area > out/area.svg
```

## Choose a crate

The root crate re-exports all four components. The package links below
lead to runnable examples using the individual crates. For a standalone
typesetting project, depend on both `helixdraw-typeset` and `helixdraw-ir`
to construct the font, color and style inputs.

| Module | Package | Responsibility |
| --- | --- | --- |
| `ir` | [`helixdraw-ir`](crates/helixdraw-ir/README.md) | Drawing instructions, fonts, metrics and borrowed pages |
| `geometry` | [`helixdraw-geometry`](crates/helixdraw-geometry/README.md) | Paths, arrowheads, projection and ink bounds |
| `typeset` | [`helixdraw-typeset`](crates/helixdraw-typeset/README.md) | Paragraphs, lists, tables and mathematical layout |
| `render` | [`helixdraw-render`](crates/helixdraw-render/README.md) | SVG, HTML, PDF and optional raster output |

Enable the `png` feature on `helixdraw` or `helixdraw-render` for
`render::png` and `render::terminal`. Terminal preview rejects formulas.
Use `svg::to_svg_with_options` and `svg::to_html_with_options` to handle
invalid XML text or unsupported output options as errors.

## Documentation

The [guides](docs/README.md) include runnable examples for
[paths and framing](docs/DRAWING.md), [text and math](docs/TYPESETTING.md),
[vector output](docs/OUTPUT.md) and [raster layers](docs/RASTER.md).
See [architecture](docs/ARCHITECTURE.md) for the data flow and
[maintenance](docs/MAINTENANCE.md) for local checks, packaging and
[release recovery](docs/MAINTENANCE.md#发布与恢复).

To build an offline copy of the manual and the API for all five crates, run
`python3 tools/pages.py` from the repository root with Python 3.11 or later.
Open `target/pages/index.html`. The build uses Rust, rustdoc and the Python
standard library.

## License

The code is distributed under the [MIT license](LICENSE). Each crate with
code adapted from RaTeX and KaTeX includes a NOTICE and the original
licenses. The text and math fonts in `helixdraw-ir` are distributed under
the SIL Open Font License 1.1. See the [font notices](crates/helixdraw-ir/assets/fonts)
for attribution and license texts. The render tests include a small
[OpenType fixture](crates/helixdraw-render/tests/fixtures/README.md)
under the same font license.
