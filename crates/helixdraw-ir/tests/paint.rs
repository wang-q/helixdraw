//! Sample the ink a caller gets from resolved styles and point markers.
use helixdraw_ir::{Item, P, Paint, Rgba, Style, Tile};

const INK: Rgba = Rgba::with_alpha(1., 0., 0., 0.5);

fn dot(fill: Paint) -> Rgba {
    Item::Point {
        name: String::new(),
        pos: P::new(1., 2.),
        dot: true,
        style: Style {
            fill: Some(fill),
            ..Style::default()
        },
    }
    .dot()
    .unwrap()
    .1
}

#[test]
fn point_markers_keep_the_alpha_of_both_tinted_and_precolored_tiles() {
    for (tile, expected) in [
        (Tile::Dots, "#ff000040"),
        (Tile::Bricks, "#ff000040"),
        (Tile::Stars, "#ff000040"),
        (Tile::LinesLightBlue, "#e6e6ff40"),
        (Tile::DotsLightSteelBlue, "#afc3dd40"),
    ] {
        let paint = Paint::Pattern { tile, color: INK }.fade(0.5);
        let sample = dot(paint);
        assert_eq!(sample.hex(), expected, "{tile:?}");
        assert_eq!(sample.a, 0.25);
        assert_eq!(dot(paint.fade(0.)).a, 0.);
    }
}
