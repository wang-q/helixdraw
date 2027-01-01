# helixdraw-typeset

Lay out formulas, paragraphs, lists and tables. A host supplies resolved
`node::Node` values and literal text. Use `helixdraw-ir` alongside this
crate for fonts, colors and the resulting drawing items.

## Put text and a formula on one baseline

In the built-in monospaced face at size 10, the six letters in “Radius”
and the following space occupy 42 logical pixels. The formula starts
at that offset on the same baseline. Its `source` is a label retained
in the output. Its `body` determines what gets drawn.

```rust
use helixdraw_ir::{
    Item, MathStyle, Rgba,
    font::{Cut, Face, Font},
    layout::Align,
};
use helixdraw_typeset::{
    fragment::{self, Options, Part},
    node::{Glyph, Mode, Node},
};

fn main() -> Result<(), String> {
    let label = [
        Part::Text("Radius "),
        Part::Math {
            source: "r",
            style: MathStyle::Inline,
            body: vec![Node::Ord { glyph: Glyph::new('r'), mode: Mode::Math }],
        },
    ];
    let options = Options {
        font: Font::builtin(),
        face: Face::Mono,
        cut: Cut::Plain,
        size: 10.,
        color: Rgba::rgb(0., 0., 0.),
        width: None,
        align: Align::Left,
    };
    let block = fragment::typeset(&label, options)?;
    assert!(block.measure().width > 42.);
    let row = block.into_row();
    let (Item::Math { pos, .. }, _) = row.items.last().unwrap() else {
        panic!("expected a formula");
    };
    assert!((pos.x - 42.).abs() < 1e-4);
    assert_eq!(pos.y, 0.);
    Ok(())
}
```

Set `Options::width` to a positive column width in logical pixels for
word wrapping. A word joined to a formula without a space stays together.
Layout returns an error if an indivisible unit exceeds the column width.
Use `Block::append_to` to position a measured block in a larger row.

## Lay out a formula on its own

Use `typeset` for a single size. For repeated placements, `prepare`
returns a layout in em. For each size, check that it is nonnegative and call
`Prepared::geometry_is_finite(size)` before converting to logical pixels.

```rust
use helixdraw_ir::{MathStyle, Rgba};
use helixdraw_typeset::{node::{Glyph, Mode, Node}, prepare};

fn main() -> Result<(), String> {
    let radius = [Node::Ord { glyph: Glyph::new('r'), mode: Mode::Math }];
    let layout = prepare(&radius, Rgba::rgb(0., 0., 0.), MathStyle::Inline)?;
    for size in [12., 24.] {
        assert!(layout.geometry_is_finite(size));
        let pixels = layout.typeset(size);
        assert!(pixels.metrics.width > 0.);
        assert_eq!(pixels.parts.len(), 1);
    }
    Ok(())
}
```
