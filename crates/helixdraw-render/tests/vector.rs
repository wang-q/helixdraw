//! The same geometric and paint decisions must reach both vector formats.
use helixdraw_render::{
    ir::{
        Arrow, Bounds, Cap, Dash, Drawing, Fading, FillRule, Item, Join, P, Paint, Rgba,
        Seg, Side, Style, Subpath, Tile, Tip, TipFill, TipKind, font::Font,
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
    assert_eq!(p.matches("/TilingType 1").count(), 5);
    assert!(p.contains("/BBox [0 0 6.326277 6.326277]"));
    assert!(p.contains("/XStep 6.326277") && p.contains("/YStep 6.326277"));
    assert!(p.contains("/Pattern cs") && p.contains("/P1 scn"));
    assert!(p.contains("/ca 0.5"));
}

#[test]
fn a_dashed_double_stroke_repeats_the_phase_but_fills_once() {
    let style = Style {
        stroke: Some(RED),
        fill: Some(Paint::Solid(BLUE)),
        width: 2.,
        double: Some(BLUE),
        core: Some(3.),
        dash: Dash::of(&[3., 2.]),
        dashphase: 1.,
        cap: Cap::Rect,
        join: Join::Bevel,
        ..Style::default()
    };
    let item = Item::Line {
        pts: vec![P::new(0., 0.), P::new(12., 16.), P::new(30., 6.)],
        closed: true,
        style,
    };
    let (s, p) = export(&[item]);
    assert_eq!(s.matches(r##"fill="#0000ff80""##).count(), 1);
    for attr in [
        r#"stroke-dashoffset="1""#,
        r#"stroke-linecap="square""#,
        r#"stroke-linejoin="bevel""#,
    ] {
        assert_eq!(s.matches(attr).count(), 2);
    }
    assert!(s.contains(r#"stroke-width="7""#) && s.contains(r#"stroke-width="3""#));
    assert_eq!(p.matches("[3 2] 1 d").count(), 2);
    assert!(p.contains("7 w") && p.contains("3 w"));
}

#[test]
fn multiple_subpaths_clip_with_the_same_hole_rule() {
    let a = P::new(2., 2.);
    let b = P::new(6., 6.);
    let shape = Item::Path {
        subpaths: vec![
            Subpath::new(
                a,
                vec![Seg::Line(P::new(30., 2.)), Seg::Line(P::new(30., 30.))],
                true,
            ),
            Subpath::new(
                b,
                vec![Seg::Curve {
                    c1: P::new(10., 10.),
                    c2: P::new(15., 8.),
                    to: P::new(20., 6.),
                }],
                true,
            ),
        ],
        style: Style {
            fillrule: FillRule::EvenOdd,
            ..Style::default()
        },
    };
    let child = painted(Paint::Solid(RED), None);
    let (s, p) = export(&[Item::Clip {
        region: Box::new(shape),
        items: vec![child],
    }]);
    assert!(
        s.contains(r#"clip-rule="evenodd""#)
            && s.split_once(" Z")
                .unwrap()
                .1
                .trim_start()
                .starts_with("M 6 -6")
    );
    assert!(p.contains("W*\nn"));
    assert!(p.contains("10 10 15 8 20 6 c"));
}

#[test]
fn thin_wedges_and_reversed_arcs_keep_radius_and_direction() {
    let center = P::new(20., 20.);
    let style = Style {
        stroke: Some(RED),
        ..Style::default()
    };
    let arc = Item::Arc {
        center,
        r: 10.,
        from: 0.,
        to: -270.,
        style: style.clone(),
    };
    let wedge = Item::Wedge {
        center,
        inner: 5.,
        outer: 5.001,
        from: 0.,
        to: 90.,
        style,
    };
    let (s, p) = export(&[arc, wedge]);
    assert!(s.contains("M 30 -20 A 10 10 0 1 1 20 -30"));
    assert!(s.contains("A 5.001 5.001 0 0 0") && s.contains("A 5 5 0 0 1"));
    assert!(p.lines().filter(|l| l.ends_with(" c")).count() >= 5);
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

#[test]
fn a_small_nonzero_phase_is_preserved_at_the_same_precision_as_the_dash() {
    for phase in [-0.001, 0.001] {
        let item = Item::Line {
            pts: vec![P::new(0., 0.), P::new(1., 0.)],
            closed: false,
            style: Style {
                stroke: Some(RED),
                width: 0.002,
                dash: Dash::of(&[0.003, 0.004]),
                dashphase: phase,
                ..Style::default()
            },
        };
        let (svg, pdf) = export(&[item]);
        assert!(svg.contains(r#"stroke-dasharray="0.003 0.004""#));
        assert!(
            svg.contains(&format!(r#"stroke-dashoffset="{phase}""#)),
            "{svg}"
        );
        assert!(pdf.contains(&format!("[0.003 0.004] {phase} d")));
    }
}

#[test]
fn out_of_range_finite_color_channels_are_clamped_in_both_formats() {
    let line = Item::Line {
        pts: vec![P::new(0., 0.), P::new(10., 0.)],
        closed: false,
        style: Style {
            stroke: Some(Rgba::rgb(1.5, -0.5, 0.25)),
            ..Style::default()
        },
    };
    let (xml, pdf) = export(&[line]);
    assert!(xml.contains(r##"stroke="#ff0040""##));
    assert!(pdf.contains("1 0 0.25 RG"));
}

#[test]
fn shading_fade_and_masked_tiles_each_get_one_soft_mask() {
    let shade = Paint::Shade {
        top: RED,
        bottom: BLUE,
        angle: 0.,
    };
    let fade = Fading::Side {
        side: Side::South,
        angle: 0.,
    };
    let dots = Paint::Pattern {
        tile: Tile::Dots,
        color: RED,
    };
    for (fill, mask) in [
        (shade, None),
        (Paint::Fade(RED), None),
        (Paint::Solid(RED), Some(fade)),
        (dots, Some(fade)),
    ] {
        let (_, p) = export(&[painted(fill, mask), painted(Paint::Solid(RED), None)]);
        assert_eq!(p.matches("/S /Luminosity").count(), 1, "{fill:?}");
        assert!(p.contains("/DeviceGray") && p.contains("/Group"));
        assert!(p.contains("/SMask /None"));
        if fill == dots {
            assert!(p.contains("/PatternType 1"));
        }
    }
}

#[test]
fn fading_and_a_parent_clip_release_their_masks_before_the_next_fill() {
    let rect = |x, alpha, fading| Item::Rect {
        min: P::new(x, 10.),
        max: P::new(x + 20., 30.),
        radius: 0.,
        style: Style {
            fill: Some(Paint::Solid(Rgba { a: alpha, ..RED })),
            fading,
            ..Style::default()
        },
    };
    let clip = Item::Clip {
        region: Box::new(Item::Rect {
            min: P::new(0., 0.),
            max: P::new(55., 40.),
            radius: 0.,
            style: Style::default(),
        }),
        items: vec![
            rect(
                5.,
                1.,
                Some(Fading::Side {
                    side: Side::South,
                    angle: 0.,
                }),
            ),
            rect(30., 0.5, None),
        ],
    };
    let (svg, pdf) = export(&[clip, rect(55., 0.25, None)]);
    assert_eq!(svg.matches("mask=\"url(").count(), 1);
    let after_fade = pdf.split_once("/ca 0.5").unwrap().1;
    let before_outer = after_fade.split_once("/ca 0.25").unwrap().0;
    assert!(before_outer.contains("/SMask /None"));
}
