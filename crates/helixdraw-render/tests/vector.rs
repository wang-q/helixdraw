//! The same geometric and paint decisions must reach both vector formats.
use helixdraw_render::{
    ir::{
        Arrow, Bounds, Drawing, Fading, FillRule, Item, P, Paint, Rgba, Side, Style,
        Tile, Tip, TipFill, TipKind, font::Font,
    },
    pdf, svg,
};

const RED: Rgba = Rgba::rgb(1., 0., 0.);
const BLUE: Rgba = Rgba::with_alpha(0., 0., 1., 0.5);
fn export(items: &[Item]) -> (String, String) {
    let page = Drawing {
        items,
        bounds: Bounds {
            min: P::new(-5., -5.),
            max: P::new(80., 60.),
        },
        font: Font::builtin(),
    };
    let svg = svg::to_svg_with_options(page, Default::default()).unwrap();
    let pdf = pdf::to_pdf(page).unwrap();
    (svg, String::from_utf8_lossy(&pdf).into_owned())
}

fn painted(fill: Paint, fading: Option<Fading>) -> Item {
    Item::Ellipse {
        center: P::new(30., 24.),
        rx: 25.,
        ry: 10.,
        style: Style {
            fill: Some(fill),
            fading,
            fillrule: FillRule::EvenOdd,
            stroke: Some(RED),
            ..Style::default()
        },
    }
}

#[test]
fn varying_alpha_and_an_outer_mask_have_separate_resources() {
    for (fill, fade, kind) in [
        (
            Paint::Shade {
                top: RED,
                bottom: BLUE,
                angle: 45.,
            },
            Fading::Side {
                side: Side::East,
                angle: 0.,
            },
            "linearGradient",
        ),
        (
            Paint::Radial {
                center: RED,
                edge: BLUE,
            },
            Fading::Ring { solid: 0.3 },
            "radialGradient",
        ),
        (
            Paint::Fade(BLUE),
            Fading::Circle { solid: 0.5 },
            "radialGradient",
        ),
    ] {
        let (s, p) =
            export(&[painted(fill, Some(fade)), painted(Paint::Solid(RED), None)]);
        assert!(s.contains(kind) && s.contains(r#"mask="url(#mask0)""#));
        assert_eq!(s.matches("<mask ").count(), 1);
        assert_eq!(p.matches("/S /Luminosity").count(), 2, "{fill:?}");
        for name in ["/DeviceGray", "/SMask /None", "/Subtype /Form", "/I true"] {
            assert!(p.contains(name), "missing {name} for {fill:?}");
        }
    }
}

#[test]
fn equal_alpha_shading_uses_a_single_opacity_and_ball_shading_has_five_stops() {
    let color = Rgba { a: 0.5, ..RED };
    let (s, p) = export(&[painted(
        Paint::Shade {
            top: color,
            bottom: BLUE,
            angle: 0.,
        },
        None,
    )]);
    assert!(s.contains(r##"stop-color="#ff000080""##));
    assert!(p.contains("/ca 0.5") && p.contains("/ShadingType 2"));
    assert!(!p.contains("/S /Luminosity"));
    let (s, p) = export(&[painted(Paint::Ball(RED), None)]);
    assert_eq!(s.matches("<stop ").count(), 5);
    assert!(s.contains(r#"fx="0.3" fy="0.3""#));
    assert!(p.contains("/ShadingType 3") && p.contains("/FunctionType 3"));
    assert_eq!(p.matches("/FunctionType 2").count(), 4);
}

#[test]
fn pattern_instances_keep_distinct_references_and_backgrounds() {
    let items = [
        Tile::Dots,
        Tile::Stars,
        Tile::Bricks,
        Tile::LinesLightBlue,
        Tile::DotsLightSteelBlue,
    ]
    .map(|tile| painted(Paint::Pattern { tile, color: BLUE }, None));
    let (s, p) = export(&items);
    for i in 0..items.len() {
        assert_eq!(s.matches(&format!("id=\"pat{i}\"")).count(), 1);
        assert_eq!(s.matches(&format!("url(#pat{i})")).count(), 1);
    }
    assert_eq!(p.matches("/PatternType 1").count(), 5);
    assert_eq!(p.matches("/PaintType 1").count(), 5);
    assert!(p.contains("/ca 0.5"));
}

#[test]
fn a_faded_curve_keeps_both_arrowheads_inside_one_mask() {
    let mut style = Style {
        stroke: Some(RED),
        arrow: Arrow::Both,
        width: 2.,
        fading: Some(Fading::Side {
            side: Side::North,
            angle: 30.,
        }),
        ..Style::default()
    };
    style.heads.start[0] = Tip {
        kind: TipKind::To,
        cap_round: true,
        join_round: true,
        ..Tip::head(2.)
    };
    style.heads.nstart = 1;
    style.heads.end[0] = Tip {
        kind: TipKind::Latex,
        fill: TipFill::Colour(BLUE),
        ..Tip::head(2.)
    };
    style.heads.nend = 1;
    let (s, p) = export(&[Item::Curve {
        p0: P::new(10., 10.),
        c1: P::new(12., 25.),
        c2: P::new(50., 20.),
        p3: P::new(64., 12.),
        style,
    }]);
    let masked = s
        .split_once(r#"<g mask="url(#mask0)">"#)
        .unwrap()
        .1
        .split_once("</g>")
        .unwrap()
        .0;
    assert_eq!(masked.matches("<path ").count(), 3);
    assert!(masked.contains(r##"fill="#0000ff80""##));
    assert!(p.contains("/S /Luminosity") && p.contains("/ca 0.5"));
}
