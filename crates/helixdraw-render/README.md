# helixdraw-render

Write resolved HelixDraw items as SVG, HTML or PDF. Enable the `png`
feature for raster layers, PNG output and terminal previews. The drawing
types are available through `helixdraw_render::ir`.

## Give one drawing two accessible outputs

The frame extends from (0, 0) to (16, 16) in logical pixels. Both
writers borrow the same items and font. The description is attached to
the SVG root and to the figure covering the PDF page.

```rust
use helixdraw_render::{
    ir::{Bounds, Drawing, Item, P, Paint, Rgba, Style, font::Font},
    pdf, svg,
};

fn main() -> Result<(), String> {
    let items = [Item::Circle {
        center: P::new(8., 8.),
        r: 4.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(0., 0., 1.))),
            ..Style::default()
        },
    }];
    let page = Drawing {
        items: &items,
        bounds: Bounds { min: P::new(0., 0.), max: P::new(16., 16.) },
        font: Font::builtin(),
    };
    let alt = "A blue disk";
    let xml = svg::to_svg_with_options(page, Default::default())?;
    let named = svg::with_alt(xml, alt)?;
    assert!(named.contains(r#"aria-label="A blue disk""#));
    assert!(named.contains("<circle"));
    let bytes = pdf::to_pdf_with_alt(page, Default::default(), alt)?;
    assert!(bytes.starts_with(b"%PDF-"));
    Ok(())
}
```

## Choose a writer

- `svg::to_svg_with_options` and `svg::to_html_with_options` report
  invalid geometry and XML text. The shorter `to_svg` and `to_html`
  wrappers can panic on invalid input.
- For selectable text, use system fonts (the default), embed the used
  font files with `to_svg_with_fonts` or subset TrueType fonts with
  `to_svg_with_subsets`. To turn text into paths, set
  `SvgOptions::outline_text`. Missing outlines can cause an error.
- `pdf::to_pdf_pages` takes an ordered slice of drawings. Use
  `pdf::to_pdf_document` for document metadata and per-page descriptions.
  Pages can have different frames and share font subsets.
- `png::to_png` takes a positive integer scale. `png::render` uses the
  supplied layers in order and takes the frame and font from the drawing.
- `terminal::render` places labels on a grid sized by `terminal::Options`.
  It reports unsupported content such as formulas and visible labels
  inside clips or opacity groups.
