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

#[test]
fn gradient_swatches_match_the_original_stops_and_the_point_marker() {
    let edge = Rgba::with_alpha(0.1, 0.25, 0.8, 1e-9);
    for paint in [
        Paint::Shade {
            top: INK,
            bottom: edge,
            angle: 30.,
        },
        Paint::Radial { center: INK, edge },
    ] {
        for t in [-1., 0., 0.25, 0.5, 1., 2.] {
            assert_eq!(paint.at(t), helixdraw_ir::mix(INK, edge, t.clamp(0., 1.)));
        }
        assert_eq!(paint.fade(0.5).at(1.).a, edge.a * 0.5);
        assert_eq!(dot(paint), edge);
    }
}

#[test]
fn a_stretched_dash_repeats_in_phase_on_both_passes_of_a_path() {
    use helixdraw_ir::{Dash, Seg};
    let mut path = Item::path(
        P::new(0., 0.),
        vec![Seg::Line(P::new(31., 0.))],
        false,
        Style {
            stroke: Some(INK),
            double: Some(Rgba::rgb(1., 1., 1.)),
            width: 2.,
            core: Some(1.),
            ..Default::default()
        },
    );
    let dash = Dash::of(&[4., 2.]).unwrap();
    let (adjusted, phase) = dash.stretched(31., 1.).unwrap();
    let [on, off] = adjusted.parts() else {
        panic!()
    };
    assert_eq!((*on, phase), (4., 3.));
    assert!(*off > 2.);
    // Subtract one dash and add the two partial end offsets.
    assert!((5. * (on + off) - (31. - on + 2. * phase)).abs() < 1e-5);
    let style = path.style_mut().unwrap();
    style.dash = Some(adjusted);
    style.dashphase = phase;
    assert!(path.geometry_is_finite());
    let pens = path
        .style()
        .unwrap()
        .paint_passes()
        .map(|pass| pass.stroke.unwrap())
        .collect::<Vec<_>>();
    assert_eq!((pens[0].width, pens[1].width), (5., 1.));
    for pen in pens {
        assert_eq!((pen.dash, pen.dashphase), (Some(adjusted), phase));
    }
    assert!(
        Dash::of(&[3., 1., 1., 1.])
            .unwrap()
            .stretched(31., 1.)
            .is_none()
    );
    assert!(Dash::of(&[0., 2.]).is_none());
}

#[test]
fn sample_straight_channels_midway_and_clamp_to_the_original_stops() {
    let dark = Rgba::rgb(0., 0., 0.);
    let light = Rgba::rgb(1., 0.5, 0.);
    let paint = Paint::Shade {
        top: dark,
        bottom: light,
        angle: 0.,
    };
    assert_eq!(paint.at(0.5), Rgba::rgb(0.5, 0.25, 0.));
    assert_eq!(paint.at(-1.), dark);
    assert_eq!(paint.at(2.), light);
    assert_eq!(Paint::Solid(light).at(0.9), light);
}
