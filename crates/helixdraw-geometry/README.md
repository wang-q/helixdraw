# helixdraw-geometry

Measure and sample HelixDraw items in logical pixels. This crate
re-exports the drawing types as `ir` and works without a renderer.

## Locate points along a path

The two segments below have lengths 30 and 10. The halfway point is
20 units along the first segment. The point at distance 35 lies on the
second segment and its tangent points up.

```rust
use helixdraw_geometry::{
    Font, P, bounds_of, geom,
    ir::{Item, Rgba, Style},
};

fn main() {
    let items = [Item::Line {
        pts: vec![P::new(0., 0.), P::new(30., 0.), P::new(30., 10.)],
        closed: false,
        style: Style {
            stroke: Some(Rgba::rgb(0.1, 0.4, 0.6)),
            width: 2.,
            ..Style::default()
        },
    }];
    let path = geom::resolve(&items[0]).unwrap();
    let samples = geom::PathSampler::new(&path);
    assert_eq!(samples.total, 40.);
    assert_eq!(samples.at_fraction(0.5).unwrap().p, P::new(20., 0.));
    let hit = samples.at_distance(35.).unwrap();
    assert_eq!(hit.p, P::new(30., 5.));
    assert_eq!(hit.tangent, (0., 1.));

    let ink = bounds_of(&items, Font::builtin()).unwrap();
    assert!(ink.min.y < 0. && ink.max.x > 30.);
}
```

`geom::at` and `geom::at_distance` are convenient for one sample.
A `PathSampler` reuses cumulative segment lengths across queries.
Cubic lengths are estimates. At a corner the incoming segment supplies
the tangent. An empty or zero-length path has no sample.

## Measure the painted result

Use `bounds_of` to combine the extents of resolved items. It accounts
for stroke widths, arrowheads and glyph overhang. Pass the font used
during layout. The result is optional because an empty drawing has no
measurable extent.

For external input, `bounds::checked_item_bounds` distinguishes an
empty contribution from non-finite geometry, including hidden children.
A clip reserves its region. The frame of an opacity group can exclude
selected children while keeping them in paint order.

When building an arrow, reserve the distances from `tips::shortening`
at the start and end before storing the shaft in the item. Measurement
and output both place the tips on that shortened path.
