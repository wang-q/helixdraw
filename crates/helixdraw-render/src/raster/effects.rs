//! Pattern cells and whole-item opacity ramps in logical coordinates.
use super::*;
use crate::units::{MM, PT};

impl Canvas<'_> {
    pub(super) fn faded(
        &mut self,
        shaft: &sk::Path,
        style: &Style,
        fade: Fading,
        b: Bounds,
        heads: Vec<tips::Arrowhead>,
    ) -> Result<(), String> {
        // Composite once so overlapping strokes, fills and tips share one opacity.
        let t = self.transform;
        let mut layer = sk::Pixmap::new(self.pixels.width(), self.pixels.height())
            .ok_or("PNG writer: invalid fading layer")?;
        Canvas {
            pixels: &mut layer,
            transform: t,
            mask: None,
        }
        .paint_item(shaft, style, heads)?;
        let (w, h) = b.size();
        let (w, h) = (w.max(0.2), h.max(0.2));
        let (cx, cy) = ((b.min.x + b.max.x) * 0.5, (b.min.y + b.max.y) * 0.5);
        let axis = if let Fading::Side { side, angle } = fade {
            let (x, y) = side.toward();
            let (s, c) = angle.to_radians().sin_cos();
            let (u, v) = ((x * c - y * s) * w, (x * s + y * c) * h);
            let len = u * u + v * v;
            Some((u / len, v / len))
        } else {
            None
        };
        let width = layer.width() as usize;
        for (i, p) in layer
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            if p[3] == 0 {
                continue;
            }
            let x = ((i % width) as f32 + 0.5 - t.tx) / t.sx - cx;
            let y = ((i / width) as f32 + 0.5 - t.ty) / t.sy - cy;
            let alpha = if let Some((u, v)) = axis {
                0.5 - x * u - y * v
            } else {
                let r = 2. * (x / w).hypot(y / h);
                match fade {
                    Fading::Circle { solid } => {
                        (1. - r) / (1. - solid).max(f32::EPSILON)
                    }
                    Fading::Ring { solid } => {
                        2. * (1. - r).min(r - solid) / (1. - solid).max(f32::EPSILON)
                    }
                    _ => unreachable!(),
                }
            }
            .clamp(0., 1.);
            for c in p {
                *c = (*c as f32 * alpha).round() as u8
            }
        }
        self.pixels.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &Default::default(),
            Transform::identity(),
            self.mask,
        );
        Ok(())
    }

    pub(super) fn pattern(
        &mut self,
        path: &sk::Path,
        rule: sk::FillRule,
        tile: Tile,
        color: Rgba,
    ) -> Result<(), String> {
        let step = match tile {
            Tile::Dots => 3. * PT,
            Tile::Stars => 3. * MM,
            Tile::Bricks => 4. * MM,
            Tile::LinesLightBlue => 4. * PT,
            Tile::DotsLightSteelBlue => 8. * PT,
        };
        let n = (step * self.transform.sx).ceil() as u32;
        if n > 8192 {
            return Err("PNG writer: pattern cell too large".into());
        }
        let mut cell =
            sk::Pixmap::new(n, n).ok_or("PNG writer: invalid pattern cell")?;
        let k = n as f32 / step;
        let t = Transform::from_scale(k, k);
        let paint = ink(color);
        let fill = |cell: &mut sk::Pixmap, p: sk::Path, c: Rgba| {
            cell.fill_path(&p, &ink(c), sk::FillRule::Winding, t, None)
        };
        match tile {
            Tile::Dots => {
                for x in [0., step] {
                    for y in [0., step] {
                        fill(
                            &mut cell,
                            PathBuilder::from_circle(x, y, 0.5 * PT).unwrap(),
                            color,
                        )
                    }
                }
            }
            Tile::Stars => {
                let mut b = PathBuilder::new();
                for (i, a) in [18f32, 162., 306., 90., 234.].into_iter().enumerate() {
                    let (s, c) = a.to_radians().sin_cos();
                    let (x, y) = (MM * (1. + c), MM * (1. + s));
                    if i == 0 {
                        b.move_to(x, y)
                    } else {
                        b.line_to(x, y)
                    }
                }
                b.close();
                fill(&mut cell, b.finish().unwrap(), color)
            }
            Tile::Bricks => {
                let mut b = PathBuilder::new();
                for (x, y, u, v) in [
                    (0., 1., 4., 1.),
                    (0., 3., 4., 3.),
                    (1., 0., 1., 1.),
                    (3., 1., 3., 3.),
                    (1., 3., 1., 4.),
                ] {
                    b.move_to(x * MM, y * MM);
                    b.line_to(u * MM, v * MM)
                }
                cell.stroke_path(
                    &b.finish().unwrap(),
                    &paint,
                    &sk::Stroke {
                        width: 0.8 * PT,
                        ..Default::default()
                    },
                    t,
                    None,
                )
            }
            Tile::LinesLightBlue => {
                let upper = Rgba::with_alpha(0.85, 0.85, 1., color.a);
                let lower = Rgba {
                    a: color.a,
                    ..tile.backdrop().unwrap()
                };
                for (y, c) in [(0., lower), (2., upper), (-2., upper)] {
                    cell.fill_rect(
                        sk::Rect::from_xywh(0., y * PT, step, 2.5 * PT).unwrap(),
                        &ink(c),
                        t,
                        None,
                    );
                }
            }
            Tile::DotsLightSteelBlue => {
                let steel = Rgba {
                    a: color.a,
                    ..tile.backdrop().unwrap()
                };
                cell.fill_rect(
                    sk::Rect::from_xywh(0., 0., step, step).unwrap(),
                    &ink(steel),
                    t,
                    None,
                );
                for (x, y) in [(2., 1.75), (6., 5.75)] {
                    for (lift, k) in [(0., 0.1), (0.5, 0.7)] {
                        let mix = |v: f32| v * 0.5 * k + 1. - k;
                        fill(
                            &mut cell,
                            PathBuilder::from_circle(x * PT, (y + lift) * PT, PT)
                                .unwrap(),
                            Rgba::with_alpha(
                                mix(steel.r),
                                mix(steel.g),
                                mix(steel.b),
                                color.a,
                            ),
                        )
                    }
                }
            }
        }
        let shader = sk::Pattern::new(
            cell.as_ref(),
            sk::SpreadMode::Repeat,
            sk::FilterQuality::Bilinear,
            1.,
            Transform::from_scale(1. / k, 1. / k),
        );
        self.pixels.fill_path(
            path,
            &sk::Paint {
                shader,
                ..Default::default()
            },
            rule,
            self.transform,
            self.mask,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(fade: Fading) -> sk::Pixmap {
        let bounds = Bounds {
            min: P::new(-10., 5.),
            max: P::new(30., 25.),
        };
        let mut pixels = sk::Pixmap::new(80, 40).unwrap();
        let mut c = Canvas {
            pixels: &mut pixels,
            transform: Transform::from_row(2., 0., 0., -2., 20., 50.),
            mask: None,
        };
        let shape =
            PathBuilder::from_rect(sk::Rect::from_xywh(-10., 5., 40., 20.).unwrap());
        let style = Style {
            fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
            ..Style::default()
        };
        c.faded(&shape, &style, fade, bounds, vec![]).unwrap();
        pixels
    }

    #[test]
    fn rotated_side_masks_follow_logical_axes_on_an_offset_canvas() {
        for (side, angle, solid, clear) in [
            (Side::East, 0., (0, 20), (79, 20)),
            (Side::West, 0., (79, 20), (0, 20)),
            (Side::East, 90., (40, 39), (40, 0)),
            (Side::South, 0., (40, 0), (40, 39)),
        ] {
            let pixels = mask(Fading::Side { side, angle });
            let alpha = |p: (u32, u32)| pixels.pixel(p.0, p.1).unwrap().alpha();
            assert!(alpha(solid) > 250 && alpha(clear) < 5, "{side:?} {angle}");
            let mid = pixels.pixel(40, 20).unwrap();
            assert!((123..=132).contains(&mid.alpha()));
            assert_eq!(mid.red(), mid.alpha());
        }
    }

    #[test]
    fn a_ring_has_a_clear_center_and_a_circle_has_a_solid_center() {
        let disk = mask(Fading::Circle { solid: 0.5 });
        let ring = mask(Fading::Ring { solid: 0.5 });
        assert_eq!(disk.pixel(40, 20).unwrap().alpha(), 255);
        assert_eq!(ring.pixel(40, 20).unwrap().alpha(), 0);
        assert!(ring.pixel(69, 20).unwrap().alpha() > 235);
        for p in [disk, ring] {
            assert_eq!(p.pixel(1, 1).unwrap().alpha(), 0);
            assert!(p.pixel(79, 20).unwrap().alpha() < 15);
        }
    }

    #[test]
    fn oversized_pattern_cells_are_rejected_before_allocating_the_tile() {
        let mut pix = sk::Pixmap::new(1, 1).unwrap();
        let mut c = Canvas {
            pixels: &mut pix,
            transform: Transform::from_scale(4096., 4096.),
            mask: None,
        };
        let shape = PathBuilder::from_circle(0., 0., 1.).unwrap();
        assert!(
            c.pattern(
                &shape,
                sk::FillRule::Winding,
                Tile::Stars,
                Rgba::rgb(1., 0., 0.)
            )
            .unwrap_err()
            .contains("cell too large")
        );
    }

    #[test]
    fn repeated_cells_keep_their_phase_ink_and_backdrop_at_a_second_period() {
        let red = Rgba::rgb(1., 0., 0.);
        for (tile, step) in [
            (Tile::Dots, 3. * PT),
            (Tile::Stars, 3. * MM),
            (Tile::Bricks, 4. * MM),
            (Tile::LinesLightBlue, 4. * PT),
            (Tile::DotsLightSteelBlue, 8. * PT),
        ] {
            let paint = |color| {
                let mut pixels = sk::Pixmap::new(128, 128).unwrap();
                let mut c = Canvas {
                    pixels: &mut pixels,
                    transform: Transform::from_scale(64. / step, 64. / step),
                    mask: None,
                };
                let rect = sk::Rect::from_xywh(0., 0., 2. * step, 2. * step).unwrap();
                c.pattern(
                    &PathBuilder::from_rect(rect),
                    sk::FillRule::Winding,
                    tile,
                    color,
                )
                .unwrap();
                pixels
            };
            let full = paint(red);
            let unpainted = paint(Rgba { a: 0., ..red });
            assert!(unpainted.data().iter().all(|&v| v == 0));
            let at = |x, y| full.pixel(x, y).unwrap();
            for (x, y) in [(2, 2), (15, 17), (32, 32), (47, 49), (60, 60)] {
                assert_eq!(at(x, y), at(x + 64, y + 64), "{tile:?}");
            }
            match tile {
                Tile::Dots => {
                    assert_eq!(at(2, 2).red(), 255);
                    assert_eq!(at(32, 32).alpha(), 0);
                }
                Tile::Stars => {
                    assert_eq!(at(21, 21).red(), 255);
                    assert_eq!(at(60, 60).alpha(), 0);
                }
                Tile::Bricks => {
                    assert_eq!(at(16, 8).red(), 255);
                    assert_eq!(at(16, 32).alpha(), 0);
                    assert_eq!(at(48, 32).red(), 255);
                }
                Tile::LinesLightBlue => {
                    assert_eq!(at(15, 17).blue(), 255);
                    assert!(at(15, 17).red() > at(15, 49).red());
                }
                Tile::DotsLightSteelBlue => {
                    assert_eq!(at(32, 32), at(2, 2));
                    assert!(at(32, 32).blue() > at(32, 32).red());
                    assert!(at(16, 18).red() < at(32, 32).red());
                }
            }
        }
    }
}
