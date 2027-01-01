//! Check the final, decoded pixels rather than a particular PNG encoding.
#![cfg(feature = "png")]

use helixdraw_render::{
    ir::{
        Arrow, Bounds, Cap, Dash, Drawing, FillRule, Item, Join, P, Paint, Rgba, Seg,
        Style, Subpath, Tip, TipFill, TipKind, font::Font,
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
