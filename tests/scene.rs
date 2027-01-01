//! Keep the same measured frame when exporting a drawing to different media.
use helixdraw::{
    geometry::{bounds_of, geom::hobby},
    ir::{Drawing, Item, P, Rgba, Style, font::Font},
    render::{pdf, svg},
};

#[test]
fn the_clip_frames_a_curve_in_screen_print_and_preview_units() -> Result<(), String> {
    let curve = hobby(
        &[P::new(-60., -4.), P::new(25., 27.), P::new(105., 0.)],
        false,
    )?;
    let items = [Item::Clip {
        region: Box::new(Item::Rect {
            min: P::new(-30., -20.),
            max: P::new(90., 40.),
            radius: 0.,
            style: Style::default(),
        }),
        items: vec![Item::Opacity {
            opacity: 0.5,
            excluded: vec![],
            items: vec![Item::Path {
                subpaths: vec![curve],
                style: Style {
                    stroke: Some(Rgba::rgb(0.1, 0.3, 0.7)),
                    width: 2.,
                    ..Style::default()
                },
            }],
        }],
    }];
    let font = Font::builtin();
    let page = Drawing {
        items: &items,
        bounds: bounds_of(&items, font).unwrap(),
        font,
    };
    assert_eq!(page.size(), (120., 60.));

    let view = r#"viewBox="-30 -40 120 60""#;
    let screen = svg::to_svg_with_options(page, Default::default())?;
    assert!(screen.contains(view));
    assert!(screen.contains(r#"width="120" height="60""#));
    assert!(screen.contains("<clipPath") && screen.contains(r#"<g opacity="0.5">"#));
    assert!(svg::to_html(page, "Curve").contains(&screen));

    // A 2 cm by 1 cm page starts at the PDF origin, even with negative IR coordinates.
    let bytes = pdf::to_pdf(page)?;
    let pdf = String::from_utf8_lossy(&bytes);
    let media = pdf
        .split_once("/MediaBox [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    let numbers = |s: &str| {
        s.split_whitespace()
            .map(|n| n.parse::<f32>().unwrap())
            .collect::<Vec<_>>()
    };
    let rect = numbers(media);
    assert_eq!(rect.len(), 4);
    assert_eq!(&rect[..2], &[0., 0.]);
    assert!((rect[2] - 144. / 2.54).abs() < 0.001);
    assert!((rect[3] - 72. / 2.54).abs() < 0.001);
    let matrix = numbers(
        pdf.lines()
            .find_map(|line| line.strip_suffix(" cm"))
            .unwrap(),
    );
    let [sx, b, c, sy, tx, ty] = matrix[..] else {
        panic!("missing PDF page transform")
    };
    assert_eq!((b, c), (0., 0.));
    assert!((sx * -30. + tx).abs() < 0.001 && (sy * -20. + ty).abs() < 0.001);
    assert!((sx * 90. + tx - rect[2]).abs() < 0.001);
    assert!((sy * 40. + ty - rect[3]).abs() < 0.001);

    #[cfg(feature = "png")]
    {
        use helixdraw::render::{png, terminal};
        let print = svg::to_print_svg(page, &[])?;
        assert!(print.contains(view) && print.contains(r#"width="20mm" height="10mm""#));
        let raster = png::to_png(page, 2)?;
        assert_eq!(&raster[12..16], b"IHDR");
        assert_eq!(&raster[16..20], &240u32.to_be_bytes());
        assert_eq!(&raster[20..24], &120u32.to_be_bytes());
        let preview = terminal::render(page, &terminal::Options::default())?;
        assert!(
            preview
                .chars()
                .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c))
        );
    }
    Ok(())
}

#[test]
fn checked_consumers_reject_arrow_counts_beyond_the_ir_stack() {
    use helixdraw::{
        geometry::bounds::checked_item_bounds,
        ir::{Arrow, Bounds, Heads, MAX_TIPS},
    };
    let font = Font::builtin();
    for (nstart, nend) in [(MAX_TIPS + 1, 1), (0, usize::MAX)] {
        let items = [Item::Line {
            pts: vec![P::new(0., 2.), P::new(40., 2.)],
            closed: false,
            style: Style {
                stroke: Some(Rgba::rgb(0., 0., 0.)),
                arrow: Arrow::Both,
                heads: Heads {
                    nstart,
                    nend,
                    ..Heads::NONE
                },
                ..Default::default()
            },
        }];
        let page = Drawing {
            items: &items,
            bounds: Bounds {
                min: P::new(0., 0.),
                max: P::new(40., 4.),
            },
            font,
        };
        assert!(checked_item_bounds(&items[0], font).is_err());
        assert!(svg::to_svg_with_options(page, Default::default()).is_err());
        assert!(pdf::to_pdf(page).is_err());
        #[cfg(feature = "png")]
        {
            use helixdraw::render::{png, terminal};
            assert!(png::to_png(page, 1).is_err());
            assert!(terminal::render(page, &terminal::Options::default()).is_err());
        }
    }
}

#[test]
fn panel_clips_limit_data_but_leave_labels_outside() -> Result<(), String> {
    use helixdraw::ir::{
        Anchor,
        font::{Cut, Face},
    };
    let font = Font::builtin();
    let ink = Rgba::rgb(0.1, 0.3, 0.7);
    let mut items = Vec::new();
    for x in [0., 110.] {
        items.push(Item::Clip {
            region: Box::new(Item::Rect {
                min: P::new(x, 0.),
                max: P::new(x + 100., 80.),
                radius: 0.,
                style: Style::default(),
            }),
            items: vec![Item::Line {
                pts: vec![P::new(-100., 40.), P::new(300., 40.)],
                closed: false,
                style: Style {
                    width: 8.,
                    stroke: Some(ink),
                    ..Style::default()
                },
            }],
        });
    }
    let b = bounds_of(&items, font).unwrap();
    assert_eq!(b.min, P::new(0., 0.));
    assert_eq!(b.max, P::new(210., 80.));
    for (pos, text) in [
        (P::new(20., -20.), "Position"),
        (P::new(220., 40.), "Legend"),
    ] {
        items.push(Item::Text {
            pos,
            text: text.into(),
            size: 12.,
            anchor: Anchor::West,
            color: ink,
            face: Face::Ui,
            cut: Cut::Plain,
            rotate: 0.,
            text_length: None,
        });
    }
    let bounds = bounds_of(&items, font).unwrap();
    assert!(bounds.max.x > 220. && bounds.min.y < -20.);
    assert_eq!((bounds.min.x, bounds.max.y), (0., 80.));
    let view = Drawing {
        items: &items,
        font,
        bounds,
    };
    let out = svg::to_svg_with_options(view, Default::default())?;
    assert_eq!(out.matches("clip-path=").count(), 2);
    let (_, after) = out.rsplit_once("</g>").unwrap();
    assert!(after.contains(">Position<") && after.contains(">Legend<"));
    let bytes = pdf::to_pdf(view)?;
    let pdf = String::from_utf8_lossy(&bytes);
    assert_eq!(pdf.lines().filter(|line| *line == "W").count(), 2);
    Ok(())
}
