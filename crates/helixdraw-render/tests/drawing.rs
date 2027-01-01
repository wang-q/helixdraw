//! Render a hand-built page with no figure or compiler dependency.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, Item, MathDraw, MathLayout, MathStyle, P, Paint, Rgba,
        Style, font::Font, math_font::FontId,
    },
    pdf, svg,
};

#[test]
fn resolved_math_needs_no_tex_source() {
    let color = Rgba::rgb(0., 0., 0.);
    let parts = MathLayout {
        width: 1.,
        height: 0.8,
        depth: 0.2,
        baseline: 0.8,
        axis: 0.25,
        items: vec![
            MathDraw::Glyph {
                x: 0.,
                y: 0.8,
                scale: 1.,
                font: FontId::MathItalic,
                char_code: 'x' as u32,
                color,
            },
            MathDraw::Line {
                x: 0.,
                y: 0.9,
                width: 1.,
                thickness: 0.05,
                color,
                dashed: false,
            },
        ],
    };
    let size = 18.;
    let items = [Item::Math {
        pos: P::new(0., 0.),
        anchor: Anchor::West,
        rotate: 12.,
        latex: String::new(),
        size,
        color,
        style: MathStyle::Inline,
        metrics: parts.metrics(size),
        parts,
    }];
    let page = Drawing {
        items: &items,
        bounds: Bounds {
            min: P::new(-8., -8.),
            max: P::new(30., 25.),
        },
        font: Font::builtin(),
    };
    let xml = svg::to_svg(page);
    assert!(xml.contains("<path") && xml.contains("<rect"));
    assert!(pdf::to_pdf(page).unwrap().starts_with(b"%PDF"));
    #[cfg(feature = "png")]
    assert!(
        helixdraw_render::png::to_png(page, 2)
            .unwrap()
            .starts_with(b"\x89PNG")
    );
}

#[test]
fn point_bounds_and_colour_follow_the_visible_dot() {
    use helixdraw_geometry::bounds_of;

    let red = Rgba::rgb(1., 0., 0.);
    let blue = Rgba::rgb(0., 0., 1.);
    let pos = P::new(6., 9.);
    let bounds = Bounds::point(pos).grow(2.);
    for (dot, fill, stroke, color) in [
        (true, Some(red), Some(blue), Some(red)),
        (true, None, Some(blue), Some(blue)),
        (false, Some(red), None, None),
        (true, None, None, None),
    ] {
        let items = [Item::Point {
            pos,
            name: "p".to_string(),
            dot,
            style: Style {
                fill: fill.map(Paint::Solid),
                stroke,
                ..Style::default()
            },
        }];
        let view = Drawing {
            items: &items,
            bounds,
            font: Font::builtin(),
        };
        assert_eq!(bounds_of(&items, view.font), color.map(|_| bounds));
        let svg = svg::to_svg(view);
        if let Some(color) = color {
            assert!(
                svg.contains(&format!(r#"r="2" fill="{}""#, color.hex())),
                "{svg}"
            );
        } else {
            assert!(!svg.contains("<circle "));
        }
        let bytes = pdf::to_pdf(view).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes).contains("\nf\n"),
            color.is_some()
        );
        #[cfg(feature = "png")]
        {
            let png = helixdraw_render::png::to_png(view, 1).unwrap();
            let pix = tiny_skia::Pixmap::decode_png(&png).unwrap();
            let pixel = pix.pixel(2, 2).unwrap();
            assert_eq!(pixel.alpha(), if color.is_some() { 255 } else { 0 });
            assert_eq!(pixel.red() > 0, color == Some(red));
            assert_eq!(pixel.blue() > 0, color == Some(blue));
        }
    }
}

#[test]
fn a_nonfinite_dot_colour_is_rejected_by_pdf() {
    let pos = P::new(2., 2.);
    let items = [Item::Point {
        pos,
        name: "a".into(),
        dot: true,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(0., f32::NAN, 0.))),
            ..Style::default()
        },
    }];
    let page = Drawing {
        items: &items,
        bounds: Bounds::point(pos).grow(2.),
        font: Font::builtin(),
    };
    assert_eq!(
        pdf::to_pdf(page).unwrap_err(),
        "PDF writer: color is not finite"
    );
}

#[test]
fn hiding_a_double_stroke_keeps_only_the_arrowhead() {
    use helixdraw_geometry::tips;
    use helixdraw_render::ir::Arrow;
    let style = Style {
        stroke: None,
        width: 2.,
        double: Some(Rgba::rgb(1., 0., 0.)),
        arrow: Arrow::End,
        ..Style::default()
    };
    let (_, end) = tips::shortening(&style.heads, style.arrow, style.width);
    let items = [Item::Line {
        pts: vec![P::new(0., 0.), P::new(100. - end, 0.)],
        closed: false,
        style,
    }];
    let view = Drawing {
        items: &items,
        bounds: Bounds {
            min: P::new(0., -20.),
            max: P::new(125., 20.),
        },
        font: Font::builtin(),
    };
    let ink = helixdraw_geometry::bounds_of(&items, view.font).unwrap();
    assert!(
        (ink.min.x - 90.).abs() < 1e-4 && (ink.max.x - 100.).abs() < 1e-4,
        "{ink:?}"
    );
    let xml = svg::to_svg(view);
    assert!(!xml.contains("#ff0000"));
    assert_eq!(xml.matches("<path ").count(), 2);
    let bytes = pdf::to_pdf(view).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    assert!(!out.contains(" RG\n") && out.contains("\nf\n"));
    #[cfg(feature = "png")]
    {
        let bytes = helixdraw_render::png::to_png(view, 1).unwrap();
        let pix = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
        assert_eq!(pix.pixel(20, 20).unwrap().alpha(), 0);
        assert!(pix.pixel(95, 20).unwrap().alpha() > 0);
    }
}

#[test]
fn a_zero_width_stroke_reserves_no_space_but_its_fill_and_clip_still_work() {
    let pen = Style {
        stroke: Some(Rgba::rgb(0., 0., 1.)),
        width: 0.,
        ..Style::default()
    };
    let items = [
        Item::Circle {
            center: P::new(10., 10.),
            r: 5.,
            style: Style {
                fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
                ..pen.clone()
            },
        },
        Item::Line {
            pts: vec![P::new(0., 0.), P::new(500., 500.)],
            closed: false,
            style: pen.clone(),
        },
    ];
    let view = Drawing {
        items: &items,
        bounds: Bounds::point(P::new(10., 10.)).grow(5.),
        font: Font::builtin(),
    };
    assert_eq!(
        helixdraw_geometry::bounds_of(&items, view.font),
        Some(view.bounds)
    );
    let xml = svg::to_svg(view);
    assert!(!xml.contains("stroke-width=") && xml.contains("#ff0000"));
    let bytes = pdf::to_pdf(view).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    assert!(!out.contains("\n0 w\n") && !out.contains("\nS\n") && out.contains("\nf\n"));

    let clip = Bounds {
        min: P::new(7., 6.),
        max: P::new(13., 14.),
    };
    let region = Item::Rect {
        min: clip.min,
        max: clip.max,
        radius: 0.,
        style: pen,
    };
    let group = [Item::Clip {
        region: Box::new(region),
        items: items.to_vec(),
    }];
    assert_eq!(helixdraw_geometry::bounds_of(&group, view.font), Some(clip));
    let clipped = Drawing {
        items: &group,
        ..view
    };
    assert!(svg::to_svg(clipped).contains("clip-path="));
    let bytes = pdf::to_pdf(clipped).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("W\nn"));
}
