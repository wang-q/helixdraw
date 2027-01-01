//! A host can crop a series before asking a renderer to allocate its image.
use helixdraw_geometry::{
    Bounds, Font, P, bounds_of,
    ir::{Disks, Item, MarkerRaster, Markers, Paint, Style},
    mark, palette,
    scatter::{self, ClipBounds, RasterBudget},
};

fn batch(item: Item) -> Box<Markers> {
    let Item::Markers(points) = item else {
        panic!("expected a marker batch")
    };
    points
}

#[test]
fn crop_rounds_signed_extents_outward_and_preserves_the_channel_indices() {
    let font = Font::builtin();
    let colors =
        ["positive", "neutral", "negative"].map(|name| palette::get(name).unwrap());
    let mut points = batch(scatter::circles(
        vec![P::new(-4.25, 1.25), P::new(90., 0.), P::new(0.75, -0.5)],
        Box::new(Disks {
            radius: 0.,
            radii: Some(vec![0.5, 3., 1.5]),
            colors: Some(colors.to_vec()),
            style: Style::default(),
        }),
        Some(MarkerRaster {
            scale: 2,
            line: 11,
            col: 7,
        }),
    ));
    let clip = ClipBounds::new(Bounds {
        min: P::new(-4.375, -1.),
        max: P::new(2., 2.),
    });
    let visible = clip
        .paths(&points, font)
        .map(|item| {
            let Item::Circle { r, style, .. } = item else {
                panic!("expected a disk")
            };
            (r, style.fill)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        visible,
        [
            (0.5, Some(Paint::Solid(colors[0]))),
            (1.5, Some(Paint::Solid(colors[2])))
        ]
    );
    let req = scatter::request(&points).unwrap();
    let image = scatter::measure(&points, font, clip, req.scale)
        .unwrap()
        .unwrap();
    assert_eq!(image.bounds.min, P::new(-5., -1.5));
    assert_eq!(image.bounds.max, P::new(2.5, 2.5));
    assert_eq!((image.width, image.height), (15, 8));
    scatter::translate(&mut points, P::new(10., 0.));
    let moved = scatter::request(&points).unwrap();
    assert_eq!((moved.line, moved.col, moved.scale), (11, 7, 2));
    assert!(
        scatter::measure(&points, font, clip, req.scale)
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_rotated_outline_crossing_the_clip_edge_survives_even_with_its_center_outside() {
    let font = Font::builtin();
    let mut spec = mark::shape("square", mark::Position::Length(0.)).unwrap();
    spec.length = Some(8.);
    spec.width = Some(2.);
    spec.stroke = Some(None);
    spec.fill = Some(Some(palette::text()));
    let points = batch(scatter::outline(
        vec![P::new(0., 4.), P::new(4., 0.)],
        &spec,
        &Style::default(),
        (0., 1.),
        None,
    ));
    let origin = P::new(0., 0.);
    let frame = Bounds::point(origin).grow(1.);
    let window = Item::Circle {
        center: origin,
        r: 2.,
        style: Style::default(),
    };
    let clip = ClipBounds::new(frame).within(&window, font, 0.5);
    let paths = clip.paths(&points, font).collect::<Vec<_>>();
    assert_eq!(paths.len(), 1);
    assert_eq!(
        bounds_of(&paths, font).unwrap(),
        Bounds {
            min: P::new(-1., 0.),
            max: P::new(1., 8.)
        }
    );
    let crop = scatter::measure(&points, font, clip, 2).unwrap().unwrap();
    assert_eq!((crop.width, crop.height), (6, 4));
}

#[test]
fn the_page_budget_counts_the_filter_border_once_and_ignores_culled_images() {
    let font = Font::builtin();
    let batch = batch(scatter::circles(
        vec![P::new(0., 0.)],
        Box::new(Disks {
            radius: 4095.,
            radii: None,
            colors: None,
            style: Style {
                fill: Some(Paint::Solid(palette::text())),
                ..Style::default()
            },
        }),
        None,
    ));
    let full = ClipBounds::default();
    let mut page = RasterBudget::default();
    assert_eq!(
        page.measure(&batch, font, full, 2).err(),
        Some(scatter::TOO_LARGE)
    );
    let image = page.measure(&batch, font, full, 1).unwrap().unwrap();
    assert_eq!((image.width, image.height), (8192, 8192));
    let outside = ClipBounds::new(Bounds::point(P::new(5000., 0.)).grow(1.));
    assert!(page.measure(&batch, font, outside, 3).unwrap().is_none());
    let inside = ClipBounds::new(Bounds::ORIGIN.grow(1.));
    assert_eq!(
        page.measure(&batch, font, inside, 1).err(),
        Some(scatter::TOO_LARGE)
    );
    assert!(scatter::measure(&batch, font, inside, 1).unwrap().is_some());
}

#[test]
fn a_square_cap_can_enter_the_clip_without_the_dashed_circle_centerline() {
    use helixdraw_ir::{Cap, Dash};
    let font = Font::builtin();
    let disks = Disks {
        radius: 3.,
        radii: None,
        colors: None,
        style: Style {
            stroke: Some(palette::text()),
            width: 8.,
            cap: Cap::Rect,
            dash: Dash::of(&[1., 0.5]),
            ..Style::default()
        },
    };
    let points = batch(scatter::circles(
        vec![P::new(-7.25, 0.), P::new(-10., 0.)],
        Box::new(disks),
        None,
    ));
    let window = Bounds {
        min: P::new(0., -5.),
        max: P::new(5., 5.),
    };
    let clip = ClipBounds::new(window);
    let visible = clip.paths(&points, font).collect::<Vec<_>>();
    assert_eq!(visible.len(), 1);
    let b = bounds_of(&visible, font).unwrap();
    assert!(b.max.x > window.min.x);
    let raster = scatter::measure(&points, font, clip, 8).unwrap().unwrap();
    assert!(raster.bounds.max.x >= b.max.x);
    assert_eq!(raster.bounds.min.x, -0.125);
}

#[test]
fn a_reversed_swatch_strip_keeps_named_colors_and_leaves_none_empty() {
    use helixdraw_geometry::axis;
    let last = (palette::NAMES.len() - 1) as f64;
    let at = |i| P::new((last * axis::fraction(i as f64, [last, 0.])) as f32, 0.);
    let (centers, colors) = palette::NAMES
        .iter()
        .enumerate()
        .filter_map(|(i, name)| palette::get(name).map(|color| (at(i), color)))
        .unzip();
    let strip = batch(scatter::circles(
        centers,
        Box::new(Disks {
            radius: 0.4,
            radii: None,
            colors: Some(colors),
            style: Style::default(),
        }),
        None,
    ));
    let font = Font::builtin();
    for (i, name) in palette::NAMES.iter().rev().enumerate() {
        let clip = ClipBounds::new(Bounds::point(P::new(i as f32, 0.)).grow(0.25));
        let mut visible = clip.paths(&strip, font);
        if *name != "none" {
            let Some(Item::Circle { style, .. }) = visible.next() else {
                panic!("missing {name}")
            };
            let Some(Paint::Solid(color)) = style.fill else {
                panic!()
            };
            assert_eq!(Some(color), palette::get(name));
            if matches!(*name, "track" | "border" | "paper") {
                assert!(color.a > 0. && color.a < 1.);
            } else {
                assert_eq!(color.a, 1.);
            }
        }
        assert!(visible.next().is_none());
    }
}
