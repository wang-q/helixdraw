# helixdraw-ir

HelixDraw's drawing instructions, fonts and layout measurements. Use this
crate to build a page or consume items from another program. A page does
not need a parser, typesetter or output backend.

## Place a label by its right edge

Coordinates are logical pixels. The x axis points right and the y axis
points up. A text position lies on its baseline. This label ends at
x = 40. Each character advances six pixels in the built-in monospace face.

```rust
use helixdraw_ir::{
    Anchor, Bounds, Drawing, Item, P, Rgba, check_text,
    font::{Cut, Face, Font},
};

fn main() -> Result<(), String> {
    let label = "AGCT";
    check_text(label)?;
    let items = [Item::Text {
        pos: P::new(40., 0.),
        anchor: Anchor::East,
        text: label.into(),
        face: Face::Mono,
        cut: Cut::Plain,
        size: 10.,
        color: Rgba::rgb(0.1, 0.3, 0.4),
        rotate: 0.,
        text_length: None,
    }];
    let page = Drawing {
        items: &items,
        font: Font::builtin(),
        bounds: Bounds { min: P::new(0., -10.), max: P::new(48., 16.) },
    };
    let run = page.items[0].text_placement(page.font).unwrap();
    assert_eq!(run.origin, P::new(16., 0.));
    assert_eq!(run.width, 24.);
    assert_eq!(page.size(), (48., 26.));
    Ok(())
}
```

`Drawing` borrows the items and font, and stores the frame by value.
Keep the owners alive for every use of the page. A new frame changes the
viewport without moving the items.

- Traverse items back to front. `Item::Clip` and `Item::Opacity` contain
  their own ordered children. Source positions are optional and live in
  a separate tree of `SourceOrigin` values.
- `Style::default()` has neither fill nor stroke. Choose a paint or a
  stroke color for a visible shape. `Style::paint_passes` separates the
  outer and inner strokes of a double line.
- `Item::text_placement` measures an unrotated run. Its advance is useful
  for placing the next label. Use `helixdraw-geometry` for the bounds
  of the actual ink, including overhangs and rotation.
- `check_text` checks XML characters. A width estimate for a missing
  character does not guarantee an outline. Use the same font to measure
  and export the page.
- `MathLayout` holds local, downward-positive coordinates in em.
  `MathLayout::projected` yields baseline-relative positions in logical
  pixels, with the y axis pointing up.

The text and math fonts are distributed with their SIL Open Font License
notices in `assets/fonts`. See `NOTICE` for code and data attribution.
