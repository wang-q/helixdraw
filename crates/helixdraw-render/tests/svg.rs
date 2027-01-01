//! Exercise the document writers with public IR only.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, FillRule, Item, P, Paint, PicCall, Rgba, SourceOrigin,
        Style,
        font::{self, Cut, Face, Font},
    },
    svg::{self, SvgOptions},
};

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(-8., -4.),
            max: P::new(80., 32.),
        },
        font: Font::builtin(),
    }
}
fn label(s: &str, face: Face, cut: Cut) -> Item {
    Item::Text {
        pos: P::new(24., 12.),
        text: s.into(),
        size: 12.,
        face,
        cut,
        anchor: Anchor::Center,
        color: Rgba::rgb(0., 0., 0.),
        rotate: 0.,
        text_length: None,
    }
}
fn clip(items: Vec<Item>) -> Item {
    Item::Clip {
        region: Box::new(Item::Circle {
            center: P::new(24., 12.),
            r: 18.,
            style: Style {
                fillrule: FillRule::EvenOdd,
                ..Style::default()
            },
        }),
        items,
    }
}

#[test]
fn embedded_faces_are_deduplicated_across_clips_and_keep_their_weights() {
    let bold = label("ABC", Face::Serif, Cut::Bold);
    let items = [
        bold.clone(),
        clip(vec![label("D", Face::Mono, Cut::Italic), bold]),
    ];
    let full = svg::to_svg_with_fonts(page(&items)).unwrap();
    let subset = svg::to_svg_with_subsets(page(&items)).unwrap();
    assert!(subset.len() < full.len());
    for out in [full, subset] {
        assert_eq!(out.matches("@font-face").count(), 2);
        assert_eq!(out.matches("data:font/ttf;base64,").count(), 2);
        assert!(out.contains("font-family:HxsFont0;font-weight:700;font-style:normal"));
        assert!(out.contains("font-family:HxsFont1;font-weight:400;font-style:italic"));
        assert_eq!(out.matches(r#"font-family="HxsFont0""#).count(), 2);
        assert_eq!(out.matches(r#"font-weight="700""#).count(), 2);
        assert!(out.contains(r#"clip-rule="evenodd""#));
    }
}

#[test]
fn outlines_reuse_one_path_per_cut_and_advance_over_spaces() {
    let items = [
        label("A A", Face::Mono, Cut::Plain),
        label("A", Face::Mono, Cut::Bold),
    ];
    let out = svg::to_svg_with_options(page(&items), SvgOptions { outline_text: true })
        .unwrap();
    assert_eq!(out.matches("<path id=\"glyph").count(), 2);
    assert_eq!(out.matches("xlink:href=\"#glyph0\"").count(), 2);
    assert_eq!(out.matches("xlink:href=\"#glyph1\"").count(), 1);
    assert!(out.contains("translate(13.2 -12)") && out.contains("translate(27.6 -12)"));
    assert!(!out.contains("<text"));
}

#[test]
fn source_groups_preserve_the_definition_and_the_call_in_nested_clips() {
    let text = label("A", Face::Ui, Cut::Plain);
    let items = [clip(vec![Item::Opacity {
        opacity: 0.25,
        items: vec![text],
        excluded: vec![],
    }])];
    let mut leaf = SourceOrigin::leaf(3, Some(4));
    leaf.usepic = Some(PicCall {
        line: 15,
        each_copy: Some(2),
    });
    let mut group = SourceOrigin::leaf(10, None);
    group.children.push(leaf);
    let mut parent = SourceOrigin::leaf(9, None);
    assert!(
        svg::to_svg_with_source_map(page(&items), &[])
            .unwrap_err()
            .contains("length")
    );
    assert!(
        svg::to_svg_with_source_map(page(&items), std::slice::from_ref(&parent))
            .unwrap_err()
            .contains("inside")
    );
    parent.children.push(group);
    let out = svg::to_svg_with_source_map(page(&items), &[parent]).unwrap();
    assert_eq!(out.matches("data-hxs-line=").count(), 3);
    assert!(out.contains(r#"data-hxs-line="3" data-hxs-each-copy="4" data-hxs-usepic-line="15" data-hxs-usepic-each-copy="2""#));
    assert_eq!(out.matches("<g ").count(), out.matches("</g>").count());

    let named = svg::with_alt(out.clone(), "A & B\t<\"C\">\r\n增长").unwrap();
    let attributes =
        r#" role="img" aria-label="A &amp; B&#9;&lt;&quot;C&quot;&gt;&#13;&#10;增长""#;
    assert!(named.lines().next().unwrap().contains(attributes));
    assert_eq!(named.replacen(attributes, "", 1), out);
    assert!(svg::with_alt(named, "again").is_err());
    assert!(svg::with_alt(out, "\n  ").is_err());
}

#[test]
fn title_alt_and_label_escape_independently() {
    let items = [label(" <A> & \"B\" \r", Face::Serif, Cut::Italic)];
    let html = svg::to_html(page(&items), "A&B");
    let named = svg::with_alt(html, "A < B\n\t\"yes\"").unwrap();
    assert!(named.contains("<title>A&amp;B</title>"));
    assert!(
        named.contains(r#"role="img" aria-label="A &lt; B&#10;&#9;&quot;yes&quot;""#)
    );
    assert!(named.contains(" &lt;A&gt; &amp; &quot;B&quot; &#13;"));
    assert!(named.contains(r#"white-space="pre""#));
    assert!(named.contains(r#"viewBox="-8 -32 88 36""#));
    assert!(svg::with_alt(named, "again").is_err());
}

#[test]
fn invalid_xml_is_reported_through_each_fallible_entry_point() {
    for ch in ['\0', '\u{1}', '\u{b}', '\u{fffe}', '\u{ffff}'] {
        let text = format!("a{ch}");
        let code = format!("U+{:04X}", ch as u32);
        let bad = [label(&text, Face::Ui, Cut::Plain)];
        let fig = page(&bad);
        let err = svg::to_svg_with_options(fig, SvgOptions::default()).unwrap_err();
        assert!(err.contains(&code), "{err}");
        assert_eq!(
            svg::to_svg_with_source_map(fig, &[SourceOrigin::leaf(3, None)])
                .unwrap_err(),
            "invalid XML character in SVG text"
        );
        let title = svg::to_html_with_options(page(&[]), &text, SvgOptions::default())
            .unwrap_err();
        assert!(title.contains(&code), "{title}");
        assert!(svg::to_html_with_fonts(fig, "title").is_err());
        assert!(svg::to_html_with_subsets(fig, "title").is_err());
        let alt = svg::with_alt(svg::to_svg(page(&[])), &text).unwrap_err();
        assert!(alt.contains(&code), "{alt}");
    }
}

#[test]
fn system_text_uses_the_requested_family_or_the_attached_cut() {
    for (face, cut, stack) in [
        (Face::Ui, Cut::Italic, "Arial, Arimo"),
        (Face::Ui, Cut::Plain, "Noto Sans SC"),
        (Face::Serif, Cut::Italic, "Times New Roman"),
        (Face::Serif, Cut::Plain, "Noto Serif SC"),
        (Face::Mono, Cut::Plain, "Fira Mono"),
    ] {
        assert!(svg::to_svg(page(&[label("x", face, cut)])).contains(stack));
    }
    let f = Font::from_bytes(font::bytes(Font::builtin_bold_italic())).unwrap();
    let items = [label("test", Face::Ui, Cut::Plain)];
    let out = svg::to_svg(Drawing {
        font: &f,
        ..page(&items)
    });
    assert!(out.contains(r#"font-weight="700" font-style="italic""#));
}

#[test]
fn a_fallible_export_rejects_nonfinite_coordinates_and_paint_geometry() {
    let mut items = [Item::Rect {
        min: P::new(0., 0.),
        max: P::new(4., 5.),
        radius: f32::NAN,
        style: Style::default(),
    }];
    assert!(svg::to_svg_with_options(page(&items), SvgOptions::default()).is_err());
    let bad = Paint::Shade {
        top: Rgba::rgb(1., 0., 0.),
        bottom: Rgba::rgb(0., 0., 1.),
        angle: f32::INFINITY,
    };
    if let Item::Rect { radius, style, .. } = &mut items[0] {
        *radius = 0.;
        style.fill = Some(bad);
    }
    assert!(svg::to_svg_with_subsets(page(&items)).is_err());
    let b = Bounds::point(P::new(0., f32::NAN));
    assert!(
        svg::to_svg_with_fonts(Drawing {
            bounds: b,
            ..page(&[])
        })
        .is_err()
    );
}

#[cfg(feature = "png")]
#[test]
fn print_images_keep_their_layer_order_sampling_and_clip() {
    use helixdraw_render::png::Raster;
    let area = Bounds {
        min: P::new(0., 0.),
        max: P::new(5., 10.),
    };
    let raster = || Raster::from_rgba(area, 1, 1, &[255, 0, 0, 255]).unwrap();
    let a = raster().place(0., false, true, Some(area)).unwrap();
    let b = raster().interpolate(true);
    let items = [label("x", Face::Ui, Cut::Plain)];
    let fig = page(&items);
    let out = svg::to_print_svg_with_subsets(fig, &[(1, &b), (0, &a)]).unwrap();
    let text = out.find("<text ").unwrap();
    assert!(out[..text].contains(r#"image-rendering="pixelated""#));
    assert!(out[text..].contains(r#"image-rendering="auto""#));
    assert!(out.contains("clip-path=\"url(#raster1)\""));
    assert_eq!(out.matches("data:image/png;base64,").count(), 2);
    assert!(out.lines().next().unwrap().contains("mm\""));
    assert!(
        svg::to_print_svg(fig, &[(2, &a)])
            .unwrap_err()
            .contains("index")
    );
    assert!(
        svg::to_print_svg(
            Drawing {
                bounds: Bounds::ORIGIN,
                ..fig
            },
            &[]
        )
        .unwrap_err()
        .contains("bounds")
    );
}

#[test]
fn small_dimensions_and_nearby_points_survive_decimal_formatting() {
    let stroke = Style {
        stroke: Some(Rgba::rgb(0., 0., 0.)),
        width: 0.001,
        ..Style::default()
    };
    let mut tiny = label("A", Face::Ui, Cut::Plain);
    let Item::Text { size, .. } = &mut tiny else {
        unreachable!()
    };
    *size = 0.001;
    let items = [
        Item::Circle {
            center: P::new(0., 0.),
            r: 0.001,
            style: stroke.clone(),
        },
        Item::Circle {
            center: P::new(2., 2.),
            r: 0.005,
            style: stroke.clone(),
        },
        Item::Line {
            pts: vec![P::new(10., 1.), P::new(10.001, 1.)],
            closed: false,
            style: stroke,
        },
        tiny,
    ];
    let out = svg::to_svg(page(&items));
    for part in [
        r#"r="0.001""#,
        r#"r="0.005""#,
        r#"stroke-width="0.001""#,
        "M 10 -1 L 10.001 -1",
        r#"font-size="0.001""#,
    ] {
        assert!(out.contains(part), "{out}");
    }
}

#[test]
fn explicit_fractional_width_overrides_only_the_multi_character_run() {
    let mut items = [
        label("1000000000000000", Face::Ui, Cut::Plain),
        label("A", Face::Ui, Cut::Plain),
    ];
    assert_eq!(svg::to_svg(page(&items)).matches("textLength=").count(), 1);
    for item in &mut items {
        let Item::Text {
            anchor,
            text_length,
            ..
        } = item
        else {
            unreachable!()
        };
        *anchor = Anchor::East;
        *text_length = Some(126.5);
    }
    for out in [
        svg::to_svg(page(&items)),
        svg::to_svg_with_fonts(page(&items)).unwrap(),
        svg::to_svg_with_subsets(page(&items)).unwrap(),
    ] {
        assert_eq!(out.matches("textLength=").count(), 1);
        let line = out
            .lines()
            .find(|line| line.contains("1000000000000000</text>"))
            .unwrap();
        assert!(line.contains(r#"textLength="126.5""#), "{line}");
    }
}

#[test]
fn attached_bold_uses_the_files_own_slant_and_weight_without_overriding_mono() {
    let read = |face| Font::from_bytes(font::bytes(face)).unwrap();
    let items = [
        label("abc", Face::Ui, Cut::Bold),
        label("abc", Face::Mono, Cut::Bold),
    ];
    for (cut, name, attr) in [
        (Font::builtin_italic(), "Arimo", r#"font-style="italic""#),
        (Font::builtin_bold(), "Noto Sans SC", r#"font-weight="700""#),
    ] {
        let family = read(Font::builtin()).with_bold(read(cut));
        let out = svg::to_svg(Drawing {
            font: &family,
            ..page(&items)
        });
        let mut runs = out.lines().filter(|line| line.contains("<text "));
        let ui = runs.next().unwrap();
        assert!(
            ui.contains(&format!(r#"font-family="{name}, "#)) && ui.contains(attr),
            "{ui}"
        );
        let mono = runs.next().unwrap();
        assert!(mono.contains("Fira Mono") && !mono.contains(name), "{mono}");
    }
}

#[test]
fn identical_attached_font_files_share_the_same_embedded_rule() {
    let load = || Font::from_bytes(font::bytes(Font::builtin())).unwrap();
    let family = load().with_bold(load());
    let items = [
        label("A", Face::Ui, Cut::Plain),
        label("B", Face::Ui, Cut::Bold),
    ];
    let view = Drawing {
        font: &family,
        ..page(&items)
    };
    for out in [
        svg::to_svg_with_fonts(view).unwrap(),
        svg::to_svg_with_subsets(view).unwrap(),
    ] {
        assert_eq!(out.matches("@font-face").count(), 1);
        assert_eq!(out.matches(r#"font-family="HxsFont0""#).count(), 2);
    }
}

#[test]
fn every_cut_has_a_matching_embedded_family_and_a_distinct_outline() {
    for face in [Face::Ui, Face::Serif, Face::Mono] {
        let items = [Cut::Plain, Cut::Bold, Cut::Italic, Cut::BoldItalic]
            .map(|cut| label("H", face, cut));
        let view = page(&items);
        for out in [
            svg::to_svg_with_fonts(view).unwrap(),
            svg::to_svg_with_subsets(view).unwrap(),
        ] {
            assert_eq!(out.matches("@font-face").count(), 4, "{face:?}");
            assert_eq!(out.matches("font-style:italic").count(), 2);
            let names = out
                .split("font-family=\"")
                .skip(1)
                .map(|tail| tail.split_once('"').unwrap().0)
                .collect::<std::collections::HashSet<_>>();
            assert_eq!(names.len(), 4);
            for name in names {
                assert!(out.contains(&format!("font-family:{name};")), "{name}");
            }
        }
        let paths =
            svg::to_svg_with_options(view, SvgOptions { outline_text: true }).unwrap();
        let shapes = paths
            .split(" d=\"")
            .skip(1)
            .map(|tail| tail.split_once('"').unwrap().0)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(shapes.len(), 4, "{face:?}");
    }
}

#[test]
fn a_single_outlined_glyph_uses_the_supplied_face_and_ignores_spacing() {
    let face = Font::from_bytes(font::bytes(Font::builtin_serif_bold())).unwrap();
    let opt = SvgOptions { outline_text: true };
    let built_in = [label("W", Face::Serif, Cut::Bold)];
    let expected = svg::to_svg_with_options(page(&built_in), opt).unwrap();
    let mut items = [label("W", Face::Ui, Cut::Plain)];
    for width in [None, Some(90.)] {
        let Item::Text { text_length, .. } = &mut items[0] else {
            unreachable!()
        };
        *text_length = width;
        let supplied = Drawing {
            font: &face,
            ..page(&items)
        };
        assert_eq!(svg::to_svg_with_options(supplied, opt).unwrap(), expected);
    }
}

#[test]
fn a_missing_glyph_in_a_later_clip_reaches_each_font_aware_export() {
    let items = [
        label("ASCII", Face::Ui, Cut::Plain),
        clip(vec![label("树", Face::Ui, Cut::Plain)]),
    ];
    let view = page(&items);
    let outline = SvgOptions { outline_text: true };
    assert!(svg::to_svg(view).contains('树'));
    for result in [
        svg::to_svg_with_fonts(view),
        svg::to_svg_with_subsets(view),
        svg::to_svg_with_options(view, outline),
        svg::to_html_with_options(view, "test", outline),
    ] {
        let err = result.unwrap_err();
        assert!(err.contains("U+6811") && err.contains('树'), "{err}");
    }
}

#[test]
fn cff_can_be_embedded_whole_or_outlined_but_has_no_true_type_subset() {
    let font = Font::from_bytes(include_bytes!("fixtures/cff-subset.otf")).unwrap();
    let items = [label("Hello", Face::Ui, Cut::Plain)];
    let view = Drawing {
        font: &font,
        ..page(&items)
    };
    let whole = svg::to_svg_with_fonts(view).unwrap();
    assert!(
        whole.contains("data:font/otf;base64,T1RUTw") && whole.contains(">Hello</text>")
    );
    let outlines =
        svg::to_svg_with_options(view, SvgOptions { outline_text: true }).unwrap();
    assert_eq!(outlines.matches("<use ").count(), 5);
    assert!(!outlines.contains("<text"));
    assert_eq!(
        svg::to_svg_with_subsets(view).unwrap_err(),
        "SVG subsetting requires TrueType outlines"
    );
}

fn painted_box(fill: Paint) -> Item {
    Item::Rect {
        min: P::new(0., 0.),
        max: P::new(20., 10.),
        radius: 0.,
        style: Style {
            fill: Some(fill),
            ..Style::default()
        },
    }
}

#[test]
fn gradient_angles_change_the_ramp_without_turning_the_box() {
    let top = Rgba::rgb(1., 0., 0.);
    let bottom = Rgba::rgb(0., 0., 1.);
    let shade = |angle| painted_box(Paint::Shade { top, bottom, angle });
    let flat = svg::to_svg(page(&[painted_box(Paint::Solid(top))]));
    assert!(!flat.contains("<defs>"));
    let xml = svg::to_svg(page(&[shade(0.), shade(90.), shade(45.)]));
    assert_eq!(xml.matches("<defs>").count(), 1);
    assert_eq!(xml.matches("<stop ").count(), 6);
    assert_eq!(
        xml.matches(r#"<rect x="0" y="-10" width="20" height="10""#)
            .count(),
        3
    );
    for (index, axis) in [
        r#"x1="0.5" y1="0" x2="0.5" y2="1""#,
        r#"x1="0" y1="0.5" x2="1" y2="0.5""#,
        r#"x1="0" y1="0" x2="1" y2="1""#,
    ]
    .iter()
    .enumerate()
    {
        assert!(
            xml.contains(&format!(r#"<linearGradient id="shade{index}" {axis}>"#)),
            "{xml}"
        );
        assert_eq!(
            xml.matches(&format!(r#"fill="url(#shade{index})""#))
                .count(),
            1
        );
    }
}

#[test]
fn gradient_stops_distinguish_radial_fill_from_a_fading_shadow() {
    let grey = Rgba::rgb(0.5, 0.5, 0.5);
    let radial = painted_box(Paint::Radial {
        center: grey,
        edge: Rgba::rgb(1., 1., 1.),
    });
    let xml = svg::to_svg(page(&[radial]));
    assert!(xml.contains(r#"<radialGradient id="radial0" cx="0.5" cy="0.5" r="0.5">"#));
    assert!(xml.contains(r##"<stop offset="0" stop-color="#808080"/><stop offset="1" stop-color="#ffffff"/>"##));
    assert!(xml.contains(r#"fill="url(#radial0)""#));
    let shadow = svg::to_svg(page(&[painted_box(Paint::Fade(grey))]));
    assert_eq!(shadow.matches("<radialGradient ").count(), 1);
    assert!(shadow.contains(r#"fill="url(#fade0)""#));
    assert_eq!(shadow.matches(r##"stop-color="#808080""##).count(), 3);
    assert!(shadow.contains(r#"offset="0.85""#));
    assert_eq!(shadow.matches(r#"stop-opacity="0""#).count(), 1);
}

#[test]
fn gradient_ball_has_an_upper_left_focus_and_five_ordered_stops() {
    for (alpha, suffix) in [(1., ""), (0.5, "80")] {
        let ball = painted_box(Paint::Ball(Rgba::with_alpha(0., 0., 1., alpha)));
        let xml = svg::to_svg(page(&[ball]));
        assert!(xml.contains(r#"cx="0.5" cy="0.5" r="1" fx="0.3" fy="0.3""#));
        let mut stops = xml.split("<stop ").skip(1);
        for (offset, rgb) in [
            ("0", "d9d9ff"),
            ("0.18", "4040ff"),
            ("0.36", "0000b3"),
            ("0.5", "000080"),
            ("1", "000000"),
        ] {
            let expected =
                format!(r##"offset="{offset}" stop-color="#{rgb}{suffix}"/>"##);
            assert!(stops.next().unwrap().starts_with(&expected), "{xml}");
        }
        assert!(stops.next().is_none());
    }
}

#[test]
fn masks_skip_empty_ink_and_restart_after_nested_groups() {
    use helixdraw_render::ir::{Fading, Side};
    let face = |side, visible: bool| {
        let ink = Rgba::rgb(0.5, 0., 1.);
        let mut item = painted_box(Paint::Solid(ink));
        let style = item.style_mut().unwrap();
        style.fading = Some(Fading::Side { side, angle: 0. });
        if !visible {
            style.fill = None;
        }
        item
    };
    let mut stroked = face(Side::South, true);
    let pen = stroked.style_mut().unwrap();
    pen.stroke = Some(Rgba::rgb(0., 0., 0.));
    pen.width = 3.;
    let items = [
        stroked,
        Item::Opacity {
            opacity: 0.5,
            items: vec![face(Side::North, false), face(Side::East, true)],
            excluded: vec![],
        },
        face(Side::West, true),
    ];
    let xml = svg::to_svg(page(&items));
    assert_eq!(xml, svg::to_svg(page(&items)));
    assert_eq!(xml.matches("<mask ").count(), 3);
    for n in 0..3 {
        assert_eq!(xml.matches(&format!(r#"id="mask{n}""#)).count(), 1);
        assert_eq!(
            xml.matches(&format!(r#"<g mask="url(#mask{n})">"#)).count(),
            1
        );
    }
    let (_, first) = xml.split_once(r#"<g mask="url(#mask0)">"#).unwrap();
    let (body, _) = first.split_once("</g>").unwrap();
    assert!(body.contains(r#"stroke-width="3""#));
    assert!(body.contains(r##"fill="#8000ff""##));
}

#[test]
fn an_ellipse_keeps_its_radii_when_the_vertical_axis_is_reflected() {
    let items = [Item::Ellipse {
        center: P::new(10., 20.),
        rx: 20.,
        ry: 10.,
        style: Style {
            stroke: Some(Rgba::rgb(0., 0., 0.)),
            ..Style::default()
        },
    }];
    let xml = svg::to_svg(page(&items));
    assert!(
        xml.contains(r#"<ellipse cx="10" cy="-20" rx="20" ry="10""#),
        "{xml}"
    );
    assert!(!xml.contains("<path "));
}
