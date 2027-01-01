//! Check the final, decoded pixels rather than a particular PNG encoding.
#![cfg(feature = "png")]

use helixdraw_render::{
    ir::{
        Arrow, Bounds, Cap, Dash, Drawing, Fading, FillRule, Item, Join, P, Paint, Rgba,
        Seg, Side, Style, Subpath, Tile, Tip, TipFill, TipKind, font::Font,
    },
    png::{self, Layer, Raster},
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
fn layers(input: &[Layer<'_>]) -> Pixmap {
    Pixmap::decode_png(&png::render(page(&[]), 1, input).unwrap()).unwrap()
}

#[test]
fn a_mask_fades_to_the_named_edge_after_clipping() {
    let mut paint = rect(PAGE, Paint::Solid(RED));
    paint.style_mut().unwrap().fading = Some(Fading::Side {
        side: Side::East,
        angle: 0.,
    });
    let region = rect(
        Bounds {
            min: P::new(0., 5.),
            max: P::new(40., 35.),
        },
        Paint::Solid(BLUE),
    );
    let pix = image(&[Item::Clip {
        region: Box::new(region),
        items: vec![paint],
    }]);
    let alpha = |x, y| pix.pixel(x, y).unwrap().alpha();
    assert!(alpha(1, 20) > 240 && alpha(38, 20) < 15);
    assert_eq!(alpha(1, 2), 0);
    assert_eq!(alpha(1, 38), 0);
}

#[test]
fn gradient_focus_and_alpha_survive_the_y_flip() {
    let render = |p| image(&[rect(PAGE, p)]);
    let linear = render(Paint::Shade {
        top: RED,
        bottom: BLUE,
        angle: 0.,
    });
    assert!(linear.pixel(20, 1).unwrap().red() > 235);
    assert!(linear.pixel(20, 38).unwrap().blue() > 235);
    let radial = render(Paint::Radial {
        center: RED,
        edge: BLUE,
    });
    assert!(radial.pixel(20, 20).unwrap().red() > 235);
    assert_eq!(radial.pixel(1, 1).unwrap().blue(), 255);
    let ball = render(Paint::Ball(BLUE));
    assert!(ball.pixel(12, 12).unwrap().red() > ball.pixel(30, 30).unwrap().red());
    let fade = render(Paint::Fade(RED));
    assert_eq!(fade.pixel(20, 20).unwrap().alpha(), 255);
    assert_eq!(fade.pixel(1, 1).unwrap().alpha(), 0);
}

#[test]
fn transparent_tiles_and_opaque_backdrops_remain_distinct() {
    for tile in [
        Tile::Dots,
        Tile::Stars,
        Tile::Bricks,
        Tile::LinesLightBlue,
        Tile::DotsLightSteelBlue,
    ] {
        let items = [rect(PAGE, Paint::Pattern { tile, color: RED })];
        let twice = Pixmap::decode_png(&png::to_png(page(&items), 2).unwrap()).unwrap();
        assert!(
            twice.pixels().iter().any(|p| *p != twice.pixels()[0]),
            "{tile:?}"
        );
        let pix = image(&items);
        let pixels = pix.pixels();
        assert!(pixels.iter().any(|p| *p != pixels[0]), "{tile:?}");
        if tile.backdrop().is_some() {
            assert!(
                pixels
                    .iter()
                    .all(|p| p.alpha() > 240 && p.blue() >= p.red()),
                "{tile:?}"
            );
        } else {
            assert!(pixels.iter().any(|p| p.alpha() == 0), "{tile:?}");
            assert!(
                pixels.iter().any(|p| p.red() > 100 && p.blue() == 0),
                "{tile:?}"
            );
        }
    }
}

#[test]
fn group_opacity_is_applied_once_even_where_the_children_overlap() {
    let red = rect(PAGE, Paint::Solid(RED));
    let blue = rect(
        Bounds {
            min: P::new(10., 0.),
            max: PAGE.max,
        },
        Paint::Solid(BLUE),
    );
    let children = [red, blue];
    let a = image(&[Item::Opacity {
        items: children.to_vec(),
        opacity: 0.5,
        excluded: vec![],
    }]);
    let b = layers(&[Layer::Group {
        opacity: 0.5,
        layers: &[Layer::Items(&children)],
    }]);
    assert_eq!(a.data(), b.data());
    let left = a.pixel(5, 15).unwrap();
    let right = a.pixel(20, 10).unwrap();
    assert!((127..=128).contains(&left.alpha()));
    assert_eq!(left.red(), left.alpha());
    assert_eq!(right.blue(), left.alpha());
    assert_eq!(right.red(), 0);
    let same_ink = image(&[Item::Opacity {
        items: vec![children[0].clone(), children[0].clone()],
        opacity: 0.5,
        excluded: vec![],
    }]);
    assert_eq!(same_ink.pixel(20, 10), Some(left));
    let invalid = Layer::Group {
        opacity: f32::NAN,
        layers: &[Layer::Items(&children)],
    };
    assert!(png::render(page(&[]), 1, &[invalid]).is_err());
}

#[test]
fn reusable_images_retain_top_first_rows_and_clip_after_reflection() {
    let rgba = [255, 0, 0, 255, 0, 0, 255, 255, 0, 255, 0, 255, 0, 0, 0, 0];
    let a = layers(&[Layer::Raster {
        bounds: PAGE,
        width: 2,
        height: 2,
        rgba: &rgba,
    }]);
    assert_eq!(a.pixel(4, 4).unwrap().red(), 255);
    assert_eq!(a.pixel(4, 35).unwrap().green(), 255);
    let clip = Bounds {
        min: PAGE.min,
        max: P::new(20., 40.),
    };
    let raster = Raster::from_rgba(PAGE, 2, 2, &rgba)
        .unwrap()
        .place(0., true, false, Some(clip))
        .unwrap();
    let b = layers(&[Layer::Image(&raster)]);
    assert_eq!(b.pixel(4, 4).unwrap().blue(), 255);
    assert_eq!(b.pixel(4, 35).unwrap().alpha(), 0);
    assert_eq!(b.pixel(35, 4).unwrap().alpha(), 0);
    let c = layers(&[Layer::Image(&raster.interpolate(true))]);
    let blend = c.pixel(19, 10).unwrap();
    assert!(blend.red() > 80 && blend.blue() > 80);
}

#[test]
fn a_clipped_point_layer_round_trips_through_rasterize() {
    let centers = [P::new(20., 10.)];
    let layer = Layer::Points {
        centers: &centers,
        radius: 6.,
        color: BLUE,
        clip: Some(Bounds {
            min: PAGE.min,
            max: P::new(20., 40.),
        }),
    };
    let img = png::rasterize(Font::builtin(), PAGE, 2, &[layer]).unwrap();
    let pix = layers(&[Layer::Image(&img)]);
    assert_eq!(pix.pixel(17, 30).unwrap().blue(), 255);
    assert_eq!(pix.pixel(22, 30).unwrap().alpha(), 0);
    assert_eq!(pix.pixel(17, 10).unwrap().alpha(), 0);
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
    // Each cap extends the first dash from [2, 6] to [1, 7].
    for x in [1, 4, 6] {
        assert_eq!(pix.pixel(x, 20).unwrap().red(), 255);
    }
    assert_eq!(pix.pixel(9, 20).unwrap().alpha(), 0);
    assert!(pix.pixel(33, 15).unwrap().blue() > 180);
}

#[test]
fn nonfinite_masks_fail_before_painting() {
    let mut item = rect(PAGE, Paint::Solid(RED));
    item.style_mut().unwrap().fading = Some(Fading::Circle { solid: f32::NAN });
    assert!(
        png::to_png(page(&[item]), 1)
            .unwrap_err()
            .contains("non-finite geometry")
    );
}

#[test]
fn rotating_a_fitted_label_moves_both_letters_into_the_same_column() {
    use helixdraw_render::ir::{
        Anchor,
        font::{Cut, Face},
    };
    let label = |rotate| Item::Text {
        pos: P::new(20., 16.),
        anchor: Anchor::Center,
        rotate,
        size: 12.,
        text: "HH".into(),
        face: Face::Mono,
        cut: Cut::Bold,
        text_length: Some(32.),
        color: RED,
    };
    let horizontal = image(&[label(0.)]);
    let vertical = image(&[label(90.)]);
    let ink = |pic: &Pixmap, x, y| pic.pixel(x, y).unwrap().red() > 100;
    for p in [7, 32] {
        assert!((p - 4..=p + 4).any(|x| ink(&horizontal, x, 20)));
        assert!((p - 4..=p + 4).any(|y| ink(&vertical, 20, y)));
    }
    for pix in [&horizontal, &vertical] {
        assert!((12..28).all(|x| (12..28).all(|y| !ink(pix, x, y))));
    }
}

#[test]
fn translucent_points_composite_in_order_on_a_top_first_image() {
    let f = Drawing {
        bounds: Bounds {
            min: PAGE.min,
            max: P::new(10., 10.),
        },
        ..page(&[])
    };
    let grid = Layer::Raster {
        bounds: f.bounds,
        width: 1,
        height: 2,
        rgba: &[255, 0, 0, 255, 0, 0, 255, 255],
    };
    let dots = Layer::Points {
        centers: &[P::new(4.5, 4.5); 2],
        radius: 2.,
        color: Rgba::with_alpha(0., 1., 0., 0.5),
        clip: Some(f.bounds),
    };
    let p = Pixmap::decode_png(&png::render(f, 1, &[grid, dots]).unwrap()).unwrap();
    assert_eq!(p.pixel(0, 0).unwrap().red(), 255);
    assert_eq!(p.pixel(0, 9).unwrap().blue(), 255);
    assert!((188..196).contains(&p.pixel(4, 5).unwrap().green()));
    assert!(
        png::render(
            f,
            1,
            &[Layer::Raster {
                bounds: f.bounds,
                width: 1,
                height: 1,
                rgba: &[]
            }]
        )
        .is_err()
    );
}

#[test]
fn clipped_points_match_individual_circles() {
    let f = Drawing {
        bounds: Bounds {
            min: PAGE.min,
            max: P::new(20., 20.),
        },
        ..page(&[])
    };
    let color = Rgba::with_alpha(0.2, 0.5, 0.9, 0.5);
    let centers = [P::new(4.25, 8.5), P::new(6.5, 8.75), P::new(15.75, 9.25)];
    let clip = Bounds {
        min: P::new(5., 5.),
        max: P::new(15., 15.),
    };
    for radius in [1.5, 3., 4.25] {
        let points = Layer::Points {
            centers: &centers,
            radius,
            color,
            clip: Some(clip),
        };
        let batch = Pixmap::decode_png(&png::render(f, 2, &[points]).unwrap()).unwrap();
        let items = [Item::Clip {
            region: Box::new(Item::Rect {
                min: clip.min,
                max: clip.max,
                radius: 0.,
                style: Style::default(),
            }),
            items: centers
                .iter()
                .map(|&center| Item::Circle {
                    center,
                    r: radius,
                    style: Style {
                        fill: Some(Paint::Solid(color)),
                        ..Default::default()
                    },
                })
                .collect(),
        }];
        let single =
            Pixmap::decode_png(&png::to_png(Drawing { items: &items, ..f }, 2).unwrap())
                .unwrap();
        assert_eq!(batch.pixel(8, 22).unwrap().alpha(), 0);
        assert!(batch.pixel(13, 22).unwrap().alpha() >= 127);
        assert_eq!(batch.pixel(31, 22).unwrap().alpha(), 0);
        assert_eq!((batch.width(), batch.height()), (40, 40));
        assert_eq!((single.width(), single.height()), (40, 40));
        // Circle masks can differ at a few antialiased edge pixels.
        assert!(
            batch
                .data()
                .iter()
                .zip(single.data())
                .filter(|(a, b)| a != b)
                .count()
                < 32
        );
    }
}

#[test]
fn non_square_gradients_use_local_bounds_and_leave_the_arrow_untouched() {
    let area = Bounds {
        min: PAGE.min,
        max: P::new(40., 20.),
    };
    let render = |fill| {
        image(&[
            rect(area, fill),
            Item::Line {
                pts: vec![P::new(3., 30.), P::new(36., 30.)],
                closed: false,
                style: Style {
                    width: 2.,
                    stroke: Some(RED),
                    arrow: Arrow::End,
                    ..Style::default()
                },
            },
        ])
    };
    let shade = render(Paint::Shade {
        top: RED,
        bottom: BLUE,
        angle: 0.,
    });
    assert!(shade.pixel(10, 21).unwrap().red() > 200);
    assert!(shade.pixel(10, 38).unwrap().blue() > 200);
    let radial = render(Paint::Radial {
        center: RED,
        edge: BLUE,
    });
    assert!(radial.pixel(20, 30).unwrap().red() > 200);
    assert!(radial.pixel(1, 30).unwrap().blue() > 200);
    let ball = render(Paint::Ball(RED));
    assert!(ball.pixel(12, 26).unwrap().green() > ball.pixel(35, 35).unwrap().green());
    // The head extends beyond the two-pixel shaft.
    for pix in [shade, radial, ball] {
        assert!((25..36).any(|x| pix.pixel(x, 8).unwrap().red() > 0));
    }
}

#[test]
fn ring_circle_and_directional_masks_fade_different_parts_of_the_same_fill() {
    for fade in [
        Fading::Circle { solid: 0.4 },
        Fading::Ring { solid: 0.4 },
        Fading::Side {
            side: Side::East,
            angle: 0.,
        },
    ] {
        let mut painted = rect(PAGE, Paint::Solid(RED));
        painted.style_mut().unwrap().fading = Some(fade);
        let pix = image(&[painted]);
        let alpha = |x| pix.pixel(x, 20).unwrap().alpha();
        // The rightmost pixel center is half a pixel inside a radius of 20.
        // The ring fades twice as fast as the disk at the outer edge.
        let expected = match fade {
            Fading::Ring { .. } => 21,
            Fading::Circle { .. } => 10,
            Fading::Side { .. } => 3,
        };
        assert!(alpha(39).abs_diff(expected) <= 1, "{fade:?}: {}", alpha(39));
        assert!(alpha(6) > 80, "{fade:?}");
        assert_eq!(alpha(20) == 0, matches!(fade, Fading::Ring { .. }));
    }
}

#[test]
fn a_two_cell_heatmap_keeps_its_grid_when_scaled_reflected_or_rotated() {
    use helixdraw_render::{pdf, svg};
    let bounds = Bounds {
        min: PAGE.min,
        max: P::new(40., 20.),
    };
    let view = Drawing {
        bounds,
        ..page(&[])
    };
    let data = [255, 0, 0, 255, 0, 0, 255, 255];
    let image = || Raster::from_rgba(bounds, 2, 1, &data).unwrap();
    let draw = |r: &Raster| {
        Pixmap::decode_png(&png::render(view, 1, &[Layer::Image(r)]).unwrap()).unwrap()
    };
    assert_eq!(draw(&image()).pixel(19, 10).unwrap().red(), 255);
    let smooth = image().interpolate(true);
    assert!((1..255).contains(&draw(&smooth).pixel(19, 10).unwrap().red()));
    let clip = Bounds {
        min: PAGE.min,
        max: P::new(25., 20.),
    };
    let flipped = smooth.place(0., true, false, Some(clip)).unwrap();
    let reflected = draw(&flipped);
    assert!(reflected.pixel(8, 10).unwrap().blue() > 200);
    assert_eq!(reflected.pixel(26, 10).unwrap().alpha(), 0);
    let rotated = draw(&image().place(180., false, false, None).unwrap());
    assert_eq!(rotated.pixel(5, 10).unwrap().blue(), 255);

    let xml = svg::to_print_svg(view, &[(0, &flipped)]).unwrap();
    assert!(xml.contains("<clipPath") && xml.contains("matrix("));
    assert!(xml.contains(r#"image-rendering="auto""#));
    let bytes = pdf::to_pdf_with_rasters(view, &[(0, &flipped)]).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    assert!(pdf.contains("/Interpolate true") && pdf.contains("/Width 2\n"));
    assert!(Raster::from_rgba(bounds, 2, 1, &[]).is_err());
    assert!(image().place(f32::NAN, false, false, None).is_err());
}

#[test]
fn nested_rectangles_clip_after_scaling_a_translated_frame() {
    let bounds = Bounds {
        min: P::new(10., 10.),
        max: P::new(30., 30.),
    };
    let clip = |min, max, child| Item::Clip {
        region: Box::new(rect(Bounds { min, max }, Paint::Solid(BLUE))),
        items: vec![child],
    };
    let inner = clip(
        P::new(14., 10.),
        P::new(25., 25.),
        rect(bounds, Paint::Solid(RED)),
    );
    let items = [clip(P::new(12., 12.), P::new(20., 20.), inner)];
    let view = Drawing {
        bounds,
        ..page(&items)
    };
    let out = png::to_png(view, 2).unwrap();
    let pixels = Pixmap::decode_png(&out).unwrap();
    assert_eq!((pixels.width(), pixels.height()), (40, 40));
    // The intersection [14, 20] by [12, 20] becomes columns 8..20, rows 20..36.
    for y in 0..40 {
        for x in 0..40 {
            let pixel = pixels.pixel(x, y).unwrap();
            let alpha = if (8..20).contains(&x) && (20..36).contains(&y) {
                255
            } else {
                0
            };
            assert_eq!(
                (pixel.red(), pixel.alpha()),
                (alpha, alpha),
                "pixel {x},{y}"
            );
        }
    }
    for scale in [0, u32::MAX] {
        assert!(png::to_png(view, scale).unwrap_err().contains("dimensions"));
    }
}
