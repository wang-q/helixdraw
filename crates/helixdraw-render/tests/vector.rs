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

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(-5., -5.),
            max: P::new(80., 60.),
        },
        font: Font::builtin(),
    }
}

fn export(items: &[Item]) -> (String, String) {
    let page = page(items);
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

fn compound(style: Style, close_first: bool) -> Item {
    let triangle = |x, closed| {
        Subpath::new(
            P::new(x, 2.),
            vec![Seg::Line(P::new(x + 10., 2.)), Seg::Line(P::new(x, 12.))],
            closed,
        )
    };
    Item::Path {
        subpaths: vec![triangle(0., close_first), triangle(40., true)],
        style,
    }
}

#[test]
fn a_compound_path_lifts_the_pen_but_paints_only_one_fill() {
    for close_first in [false, true] {
        let shape = compound(
            Style {
                fill: Some(Paint::Solid(RED)),
                stroke: Some(RED),
                ..Style::default()
            },
            close_first,
        );
        let (s, p) = export(&[shape]);
        let closes = 1 + usize::from(close_first);
        let d = s.split_once(" d=\"").unwrap().1.split_once('"').unwrap().0;
        assert_eq!(d.matches('M').count(), 2);
        assert_eq!(d.matches('Z').count(), closes);
        assert_eq!(s.matches("<path ").count(), 1);
        assert_eq!(s.matches(r##"fill="#ff0000""##).count(), 1);
        assert_eq!(p.lines().filter(|line| line.ends_with(" m")).count(), 2);
        assert_eq!(p.lines().filter(|line| *line == "h").count(), closes);
        assert_eq!(p.lines().filter(|line| *line == "B").count(), 1);
    }
}

#[test]
fn both_subpaths_reach_every_fill_effect_and_the_clip() {
    let gradient = Paint::Shade {
        top: RED,
        bottom: BLUE,
        angle: 0.,
    };
    let dots = Paint::Pattern {
        tile: Tile::Dots,
        color: RED,
    };
    let fade = Some(Fading::Side {
        side: Side::East,
        angle: 0.,
    });
    for (paint, fading) in [
        (gradient, None),
        (dots, None),
        (Paint::Solid(RED), fade),
        (gradient, fade),
    ] {
        let shape = compound(
            Style {
                fill: Some(paint),
                fading,
                ..Style::default()
            },
            false,
        );
        let (s, p) = export(&[shape]);
        assert!(s.contains("M 40 -2"), "{paint:?}");
        assert_eq!(s.matches("<mask ").count(), usize::from(fading.is_some()));
        if fading.is_some() {
            // Fit one mask to the union of both triangles.
            assert!(s.contains(r#"x1="0" y1="-7" x2="50" y2="-7""#), "{s}");
        }
        assert!(p.lines().any(|line| line == "40 2 m"), "{paint:?}");
    }
    let region = compound(
        Style {
            fillrule: FillRule::EvenOdd,
            ..Style::default()
        },
        false,
    );
    let (s, p) = export(&[Item::Clip {
        region: Box::new(region),
        items: vec![painted(Paint::Solid(RED), None)],
    }]);
    assert!(s.contains("M 40 -2") && s.contains(r#"clip-rule="evenodd""#));
    assert!(p.lines().any(|line| line == "40 2 m") && p.contains("W*\nn"));
}

#[test]
fn both_dashed_pens_restart_at_the_second_subpath() {
    let shape = compound(
        Style {
            stroke: Some(RED),
            double: Some(BLUE),
            core: Some(2.),
            dash: Dash::of(&[8., 4.]),
            dashphase: 3.,
            ..Style::default()
        },
        false,
    );
    let (s, p) = export(&[shape]);
    assert_eq!(s.matches("M 40 -2").count(), 2);
    assert_eq!(s.matches(r#"stroke-dashoffset="3""#).count(), 2);
    assert_eq!(p.lines().filter(|line| line.ends_with(" m")).count(), 4);
    for op in ["40 2 m", "h", "S", "[8 4] 3 d"] {
        assert_eq!(p.lines().filter(|line| *line == op).count(), 2, "{op}");
    }
}

#[test]
fn double_strokes_fill_once_and_never_emit_a_zero_width_core() {
    for (width, core, outer, inner) in [
        (2., None, 6, Some(2)),
        (2., Some(7.), 11, Some(7)),
        (2., Some(4.), 8, Some(4)),
        (3., Some(0.), 6, None),
    ] {
        let style = Style {
            stroke: Some(RED),
            width,
            double: Some(BLUE),
            core,
            fill: Some(Paint::Solid(RED)),
            ..Style::default()
        };
        let (s, p) = export(&[Item::Line {
            pts: vec![P::new(0., 0.), P::new(20., 0.), P::new(0., 10.)],
            closed: true,
            style,
        }]);
        assert_eq!(
            s.matches("<path ").count(),
            1 + usize::from(inner.is_some())
        );
        assert_eq!(s.matches(r##"fill="#ff0000""##).count(), 1);
        assert!(!p.lines().any(|line| line == "0 w"));
        let widths = p
            .lines()
            .filter_map(|line| line.strip_suffix(" w"))
            .collect::<Vec<_>>();
        let expected = std::iter::once(outer)
            .chain(inner)
            .map(|w| w.to_string())
            .collect::<Vec<_>>();
        assert_eq!(widths, expected);
        for w in expected {
            assert!(s.contains(&format!("stroke-width=\"{w}\"")), "{s}");
        }
    }
}

fn angled_line(style: Style) -> Item {
    Item::Line {
        pts: vec![P::new(0., 0.), P::new(20., 30.), P::new(40., 0.)],
        closed: false,
        style: Style {
            stroke: Some(RED),
            ..style
        },
    }
}

#[test]
fn svg_caps_and_joins_are_independent_and_only_miters_have_a_limit() {
    let (default, _) = export(&[angled_line(Style::default())]);
    assert!(default.contains(r#"stroke-miterlimit="10""#));
    assert!(!default.contains("stroke-linejoin") && !default.contains("stroke-linecap"));
    for (cap, cap_name) in [(Cap::Round, "round"), (Cap::Rect, "square")] {
        for (join, join_name) in [
            (Join::Round, "round"),
            (Join::Bevel, "bevel"),
            (Join::Miter, "miter"),
        ] {
            let (s, _) = export(&[angled_line(Style {
                cap,
                join,
                miterlimit: 25.,
                ..Style::default()
            })]);
            assert!(s.contains(&format!("stroke-linecap=\"{cap_name}\"")));
            if join == Join::Miter {
                assert!(s.contains(r#"stroke-miterlimit="25""#));
                assert!(!s.contains("stroke-linejoin"));
            } else {
                assert!(s.contains(&format!("stroke-linejoin=\"{join_name}\"")));
                assert!(!s.contains("stroke-miterlimit"));
            }
        }
    }
}

#[test]
fn the_even_odd_rule_requires_a_fill() {
    for (fill, fillrule, show) in [
        (Some(Paint::Solid(RED)), FillRule::EvenOdd, true),
        (Some(Paint::Solid(RED)), FillRule::NonZero, false),
        (None, FillRule::EvenOdd, false),
    ] {
        let (s, p) = export(&[angled_line(Style {
            fill,
            fillrule,
            ..Style::default()
        })]);
        assert_eq!(s.contains("fill-rule="), show);
        if show {
            assert!(s.contains(r#"fill-rule="evenodd""#));
        }
        assert_eq!(p.lines().any(|line| line == "B*"), show);
    }
}

#[test]
fn a_nonzero_dash_offset_requires_a_pattern() {
    let pattern = Dash::of(&[20., 10.]);
    for (dash, phase) in [(pattern, 10.), (pattern, 0.), (None, 5.)] {
        let has_dashes = dash.is_some();
        let (s, _) = export(&[angled_line(Style {
            dash,
            dashphase: phase,
            ..Style::default()
        })]);
        assert_eq!(s.contains(r#"stroke-dasharray="20 10""#), has_dashes);
        if has_dashes && phase != 0. {
            assert!(s.contains(r#"stroke-dashoffset="10""#));
        } else {
            assert!(!s.contains("stroke-dashoffset"));
        }
    }
}

#[test]
fn arc_sweep_depends_on_the_sign_and_large_arc_on_the_magnitude() {
    for (to, flags) in [(90., "0 0"), (-90., "0 1"), (270., "1 0"), (-270., "1 1")] {
        let (s, _) = export(&[Item::Arc {
            center: P::new(20., 20.),
            r: 10.,
            from: 0.,
            to,
            style: Style {
                stroke: Some(RED),
                ..Style::default()
            },
        }]);
        assert!(s.contains(&format!("A 10 10 0 {flags} ")), "{s}");
    }
}

#[test]
fn clip_region_tips_do_not_change_svg_or_pdf_geometry() {
    let style = Style {
        stroke: Some(RED),
        width: 2.,
        arrow: Arrow::End,
        ..Style::default()
    };
    let a = P::new(0., 0.);
    let b = P::new(40., 0.);
    let c = P::new(40., 40.);
    let mid = P::new(20., 20.);
    for region in [
        Item::Line {
            pts: vec![a, b, c],
            closed: false,
            style: style.clone(),
        },
        Item::Curve {
            p0: a,
            c1: P::new(20., 0.),
            c2: P::new(40., 20.),
            p3: c,
            style: style.clone(),
        },
        Item::Path {
            subpaths: vec![Subpath::new(
                a,
                vec![
                    Seg::Curve {
                        c1: P::new(10., 0.),
                        c2: P::new(20., 10.),
                        to: mid,
                    },
                    Seg::Curve {
                        c1: P::new(20., 30.),
                        c2: P::new(30., 40.),
                        to: c,
                    },
                ],
                false,
            )],
            style: style.clone(),
        },
        Item::Arc {
            center: a,
            r: 40.,
            from: 0.,
            to: 90.,
            style,
        },
    ] {
        let mut items = [Item::Clip {
            region: Box::new(region),
            items: vec![painted(Paint::Solid(RED), None)],
        }];
        let xml = svg::to_svg(page(&items));
        let bytes = pdf::to_pdf(page(&items)).unwrap();
        let Item::Clip { region, .. } = &mut items[0] else {
            unreachable!()
        };
        region.style_mut().unwrap().arrow = Arrow::No;
        assert_eq!(xml, svg::to_svg(page(&items)));
        assert_eq!(bytes, pdf::to_pdf(page(&items)).unwrap());
    }
}

#[test]
fn clip_window_is_defined_once_for_all_its_children() {
    let window = Item::Path {
        subpaths: vec![Subpath::new(
            P::new(0., 0.),
            vec![
                Seg::Line(P::new(60., 0.)),
                Seg::Line(P::new(60., 40.)),
                Seg::Line(P::new(0., 40.)),
            ],
            true,
        )],
        style: Style::default(),
    };
    let children = vec![
        Item::Line {
            pts: vec![P::new(0., 0.), P::new(60., 40.)],
            closed: false,
            style: Style {
                stroke: Some(RED),
                width: 2.,
                ..Style::default()
            },
        },
        Item::Circle {
            center: P::new(30., 20.),
            r: 10.,
            style: Style {
                fill: Some(Paint::Solid(RED)),
                ..Style::default()
            },
        },
    ];
    let (s, _) = export(&[Item::Clip {
        region: Box::new(window),
        items: children,
    }]);
    assert_eq!(s.matches("<clipPath ").count(), 1);
    assert_eq!(s.matches("<g ").count(), 1);
    let (defs, body) = s.split_once("</defs>").unwrap();
    let boundary = "M 0 -0 L 60 -0 L 60 -40 L 0 -40 Z";
    assert_eq!(defs.matches(boundary).count(), 1, "{s}");
    assert!(!body.contains(boundary));
    let id = defs
        .split_once("<clipPath id=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let marker = format!(r#"<g clip-path="url(#{id})">"#);
    let group = body
        .split_once(&marker)
        .unwrap()
        .1
        .split_once("</g>")
        .unwrap()
        .0;
    assert!(group.contains("stroke-width=\"2\"") && group.contains("<circle "));
}

#[test]
fn fading_a_visible_tip_without_a_shaft_keeps_both_paint_passes() {
    let mut style = Style {
        arrow: Arrow::End,
        fading: Some(Fading::Side {
            side: Side::South,
            angle: 0.,
        }),
        ..Style::default()
    };
    style.heads.end[0] = Tip {
        kind: TipKind::Stealth,
        length: 12.,
        width: 9.,
        inset: 3.,
        line: 1.,
        ink: Some(RED),
        ..Tip::head(1.)
    };
    style.heads.nend = 1;
    // Center the arrow on the page so the two raster halves meet on its axis.
    let items = [Item::Line {
        pts: vec![P::new(0., 27.5), P::new(60., 27.5)],
        closed: false,
        style,
    }];
    let (s, p) = export(&items);
    let (_, masked) = s.split_once(r#"<g mask="url(#mask0)">"#).unwrap();
    let (body, rest) = masked.split_once("</g>").unwrap();
    assert_eq!(body.matches("<path ").count(), 2, "{s}");
    assert!(!rest.contains("<path "));
    assert!(p.contains("/SMask"));

    #[cfg(feature = "png")]
    {
        let png = helixdraw_render::png::to_png(page(&items), 4).unwrap();
        let pixels = tiny_skia::Pixmap::decode_png(&png).unwrap();
        let mut halves = [0u64; 2];
        for y in 0..pixels.height() {
            for x in 0..pixels.width() {
                let alpha = pixels.pixel(x, y).unwrap().alpha();
                if x < 40 * 4 {
                    assert_eq!(alpha, 0, "shaft at {x}, {y}");
                }
                halves[usize::from(y >= pixels.height() / 2)] += u64::from(alpha);
            }
        }
        assert!(halves[0] > halves[1] && halves[1] > 0, "{halves:?}");
    }
}

#[test]
fn overlapping_shapes_stay_in_one_isolated_vector_group() {
    let children = [0., 10.].map(|x| Item::Rect {
        min: P::new(x, 0.),
        max: P::new(x + 20., 10.),
        radius: 0.,
        style: Style {
            fill: Some(Paint::Solid(RED)),
            ..Style::default()
        },
    });
    let (s, p) = export(&[Item::Opacity {
        opacity: 0.5,
        items: children.into(),
        excluded: vec![],
    }]);
    let (_, group) = s.split_once(r#"<g opacity="0.5">"#).unwrap();
    let (body, _) = group.split_once("</g>").unwrap();
    assert_eq!(body.matches("<rect ").count(), 2);
    assert_eq!(body.matches("#ff0000\"").count(), 2);
    for tag in ["/Subtype /Form", "/Transparency", "/I true", "/ca 0.5"] {
        assert!(p.contains(tag), "{tag}");
    }
    assert!(!p.contains("/Subtype /Image"));
}
