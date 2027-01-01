//! Plot a series using the same geometry and sources for paths and images.
use helixdraw::{
    geometry::{axis, bounds_of, scatter},
    ir::{
        Disks, Drawing, Item, MarkerRaster, P, PicCall, Rgba, SourceOrigin, Style,
        font::Font,
    },
    render::{pdf, svg},
};

fn plot(raster: Option<MarkerRaster>, shift: f32) -> Item {
    let points = [(1., 3.), (15., 5.), (8., 8.)]
        .map(|(x, y)| P::new((20. * axis::fraction(x, [0., 10.]) - 10.) as f32, y - 5.));
    let mut marks = scatter::circles(
        points.into(),
        Box::new(Disks {
            radius: 1.,
            radii: None,
            colors: Some(vec![
                Rgba::rgb(1., 0., 0.),
                Rgba::rgb(0., 1., 0.),
                Rgba::rgb(0., 0., 1.),
            ]),
            style: Style::default(),
        }),
        raster,
    );
    let Item::Markers(batch) = &mut marks else {
        unreachable!()
    };
    scatter::translate(batch, P::new(shift, 0.));
    Item::Clip {
        region: Box::new(Item::Rect {
            min: P::new(-10., -5.),
            max: P::new(10., 5.),
            radius: 0.,
            style: Style::default(),
        }),
        items: vec![Item::Opacity {
            opacity: 0.75,
            items: vec![marks],
            excluded: vec![],
        }],
    }
}

fn page(items: &[Item]) -> Drawing<'_> {
    let font = Font::builtin();
    Drawing {
        items,
        bounds: bounds_of(items, font).unwrap(),
        font,
    }
}

fn origin() -> SourceOrigin {
    let mut frame = SourceOrigin::leaf(20, None);
    let mut group = SourceOrigin::leaf(21, None);
    let mut series = SourceOrigin::leaf(7, Some(2));
    series.usepic = Some(PicCall {
        line: 22,
        each_copy: Some(4),
    });
    group.children.push(series);
    frame.children.push(group);
    frame
}

const SOURCE: &str = r#"data-hxs-line="7" data-hxs-each-copy="2" data-hxs-usepic-line="22" data-hxs-usepic-each-copy="4""#;
const RASTER: MarkerRaster = MarkerRaster {
    scale: 2,
    line: 7,
    col: 3,
};

#[test]
fn one_series_keeps_one_source_after_the_clip_removes_its_middle_point() {
    let items = [plot(None, 0.)];
    let scene = page(&items);
    assert_eq!(scene.size(), (20., 10.));
    let mapped = svg::to_svg_with_source_map(scene, &[origin()]).unwrap();
    assert_eq!(mapped.matches("data-hxs-line=").count(), 3);
    let (_, group) = mapped.split_once(SOURCE).unwrap();
    let (series, _) = group.split_once("</g>").unwrap();
    assert_eq!(series.matches("<circle ").count(), 2);
    assert!(
        series.contains(r#"cx="-8" cy="2""#) && series.contains(r#"cx="6" cy="-3""#)
    );
    assert!(series.find("#ff0000").unwrap() < series.find("#0000ff").unwrap());
    assert!(!mapped.contains("#00ff00"));
    let bytes = pdf::to_pdf(scene).unwrap();
    let stream = String::from_utf8_lossy(&bytes);
    assert!(stream.contains("1 0 0 rg") && stream.contains("0 0 1 rg"));
    assert!(!stream.contains("0 1 0 rg") && !stream.contains("/Subtype /Image"));
}

#[cfg(feature = "png")]
#[test]
fn translated_scatter_is_recropped_before_both_vector_exports() {
    for (shift, rect, pixels) in [
        (0., r#"x="-9.5" y="-4.5" width="17" height="8""#, (34, 16)),
        (8., r#"x="-1.5" y="0.5" width="3" height="3""#, (6, 6)),
    ] {
        let items = [plot(Some(RASTER), shift)];
        let scene = page(&items);
        let mapped = svg::to_svg_with_source_map(scene, &[origin()]).unwrap();
        let (_, group) = mapped.split_once(SOURCE).unwrap();
        let (series, _) = group.split_once("</g>").unwrap();
        assert_eq!(series.matches("<image ").count(), 1);
        assert!(series.contains(rect));
        assert!(series.contains("data:image/png;base64,"));
        let bytes = pdf::to_pdf(scene).unwrap();
        let stream = String::from_utf8_lossy(&bytes);
        // The RGB image and its soft mask use the same cropped pixel grid.
        assert_eq!(stream.matches("/Subtype /Image").count(), 2);
        assert_eq!(stream.matches(&format!("/Width {}\n", pixels.0)).count(), 2);
        assert_eq!(
            stream.matches(&format!("/Height {}\n", pixels.1)).count(),
            2
        );
        assert_eq!(scene.size(), (20., 10.));
    }
}

#[cfg(not(feature = "png"))]
#[test]
fn a_nested_explicit_raster_request_reports_the_missing_feature() {
    let items = [plot(Some(RASTER), 0.)];
    let scene = page(&items);
    let error = svg::to_svg_with_source_map(scene, &[origin()]).unwrap_err();
    assert!(error.contains("png"));
    assert_eq!(error, pdf::to_pdf(scene).unwrap_err());
}

#[cfg(feature = "png")]
#[test]
fn clipped_dashes_keep_the_same_pixels_batched_and_expanded() -> Result<(), String> {
    use helixdraw::{
        ir::{Cap, Dash},
        render::png,
    };

    let marks = scatter::circles(
        vec![P::new(-7.25, 0.)],
        Box::new(Disks {
            radius: 3.,
            radii: None,
            colors: None,
            style: Style {
                stroke: Some(Rgba::rgb(1., 0., 0.)),
                width: 8.,
                cap: Cap::Rect,
                dash: Dash::of(&[1., 0.5]),
                ..Style::default()
            },
        }),
        None,
    );
    let render = |items| {
        let scene = [Item::Clip {
            region: Box::new(Item::Rect {
                min: P::new(0., -5.),
                max: P::new(5., 5.),
                radius: 0.,
                style: Style::default(),
            }),
            items,
        }];
        png::to_png(page(&scene), 8)
    };
    let Item::Markers(batch) = &marks else {
        unreachable!()
    };
    let expanded = render(batch.paths().collect())?;
    let blank = render(vec![])?;
    assert_ne!(expanded, blank, "a projecting cap should cross the clip");
    assert!(render(vec![marks])? == expanded, "batch lost a visible cap");
    Ok(())
}
