//! Check the final, decoded pixels rather than a particular PNG encoding.
#![cfg(feature = "png")]

use helixdraw_render::{
    ir::{
        Arrow, Bounds, Cap, Dash, Drawing, Fading, FillRule, Item, Join, P, Paint, Rgba,
        Seg, Side, Style, Subpath, Tile, Tip, TipFill, TipKind, font::Font,
    },
    png::{self},
};
use tiny_skia::Pixmap;

const RED: Rgba = Rgba::rgb(1., 0., 0.);
const BLUE: Rgba = Rgba::rgb(0., 0., 1.);
const PAGE: Bounds = Bounds {
    min: P::new(0., 0.),
    max: P::new(40., 40.),
};

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: PAGE,
        font: Font::builtin(),
    }
}
fn rect(bounds: Bounds, fill: Paint) -> Item {
    Item::Rect {
        min: bounds.min,
        max: bounds.max,
        radius: 0.,
        style: Style {
            fill: Some(fill),
            ..Style::default()
        },
    }
}
fn image(items: &[Item]) -> Pixmap {
    Pixmap::decode_png(&png::to_png(page(items), 1).unwrap()).unwrap()
}

#[test]
fn a_mask_fades_to_the_named_edge_after_clipping() {
    let mut paint = rect(PAGE, Paint::Solid(RED));
    paint.style_mut().unwrap().fading = Some(Fading::Side {
        side: Side::East,
        angle: 0.,
    });
    let region = rect(
        Bounds {
            min: P::new(0., 5.),
            max: P::new(40., 35.),
        },
        Paint::Solid(BLUE),
    );
    let pix = image(&[Item::Clip {
        region: Box::new(region),
        items: vec![paint],
    }]);
    let alpha = |x, y| pix.pixel(x, y).unwrap().alpha();
    assert!(alpha(1, 20) > 240 && alpha(38, 20) < 15);
    assert_eq!(alpha(1, 2), 0);
    assert_eq!(alpha(1, 38), 0);
}

#[test]
fn gradient_focus_and_alpha_survive_the_y_flip() {
    let render = |p| image(&[rect(PAGE, p)]);
    let linear = render(Paint::Shade {
        top: RED,
        bottom: BLUE,
        angle: 0.,
    });
    assert!(linear.pixel(20, 1).unwrap().red() > 235);
    assert!(linear.pixel(20, 38).unwrap().blue() > 235);
    let radial = render(Paint::Radial {
        center: RED,
        edge: BLUE,
    });
    assert!(radial.pixel(20, 20).unwrap().red() > 235);
    assert_eq!(radial.pixel(1, 1).unwrap().blue(), 255);
    let ball = render(Paint::Ball(BLUE));
    assert!(ball.pixel(12, 12).unwrap().red() > ball.pixel(30, 30).unwrap().red());
    let fade = render(Paint::Fade(RED));
    assert_eq!(fade.pixel(20, 20).unwrap().alpha(), 255);
    assert_eq!(fade.pixel(1, 1).unwrap().alpha(), 0);
}

#[test]
fn transparent_tiles_and_opaque_backdrops_remain_distinct() {
    for tile in [
        Tile::Dots,
        Tile::Stars,
        Tile::Bricks,
        Tile::LinesLightBlue,
        Tile::DotsLightSteelBlue,
    ] {
        let pix = image(&[rect(PAGE, Paint::Pattern { tile, color: RED })]);
        let pixels = pix.pixels();
        assert!(pixels.iter().any(|p| *p != pixels[0]), "{tile:?}");
        if tile.backdrop().is_some() {
            assert!(
                pixels
                    .iter()
                    .all(|p| p.alpha() > 240 && p.blue() >= p.red()),
                "{tile:?}"
            );
        } else {
            assert!(pixels.iter().any(|p| p.alpha() == 0), "{tile:?}");
            assert!(
                pixels.iter().any(|p| p.red() > 100 && p.blue() == 0),
                "{tile:?}"
            );
        }
    }
}

#[test]
fn nested_clips_intersect_the_even_odd_hole_with_the_parent_region() {
    let square = |a, b| {
        Subpath::new(
            P::new(a, a),
            vec![
                Seg::Line(P::new(b, a)),
                Seg::Line(P::new(b, b)),
                Seg::Line(P::new(a, b)),
            ],
            true,
        )
    };
    let annulus = Item::Path {
        subpaths: vec![square(0., 40.), square(10., 30.)],
        style: Style {
            fillrule: FillRule::EvenOdd,
            ..Style::default()
        },
    };
    let top = rect(
        Bounds {
            min: P::new(0., 20.),
            max: PAGE.max,
        },
        Paint::Solid(BLUE),
    );
    let pix = image(&[Item::Clip {
        region: Box::new(top),
        items: vec![Item::Clip {
            region: Box::new(annulus),
            items: vec![rect(PAGE, Paint::Solid(RED))],
        }],
    }]);
    assert_eq!(pix.pixel(5, 5).unwrap().red(), 255);
    assert_eq!(pix.pixel(17, 15).unwrap().alpha(), 0);
    assert_eq!(pix.pixel(5, 35).unwrap().alpha(), 0);
}

#[test]
fn dashes_and_outlined_arrowheads_keep_separate_pens() {
    let mut style = Style {
        stroke: Some(RED),
        width: 2.,
        join: Join::Bevel,
        cap: Cap::Rect,
        dash: Dash::of(&[4., 6.]),
        arrow: Arrow::End,
        ..Style::default()
    };
    style.heads.end[0] = Tip {
        kind: TipKind::Circle,
        fill: TipFill::Open,
        ink: Some(BLUE),
        width: 10.,
        length: 10.,
        line: 2.,
        ..Tip::head(2.)
    };
    style.heads.nend = 1;
    // The IR shaft stops 9 px before the front of the open circle.
    let pix = image(&[Item::Line {
        pts: vec![P::new(2., 20.), P::new(29., 20.)],
        closed: false,
        style,
    }]);
    assert_eq!(pix.pixel(4, 20).unwrap().red(), 255);
    assert_eq!(pix.pixel(9, 20).unwrap().alpha(), 0);
    assert!(pix.pixel(33, 15).unwrap().blue() > 180);
}

#[test]
fn nonfinite_masks_fail_before_painting() {
    let mut item = rect(PAGE, Paint::Solid(RED));
    item.style_mut().unwrap().fading = Some(Fading::Circle { solid: f32::NAN });
    assert!(
        png::to_png(page(&[item]), 1)
            .unwrap_err()
            .contains("non-finite geometry")
    );
}
