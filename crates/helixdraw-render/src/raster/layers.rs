use super::*;
/// A transparent image positioned in logical figure coordinates.
pub struct Raster {
    pub(crate) bounds: Bounds,
    pub(crate) pixels: sk::Pixmap,
    pub(crate) smooth: bool,
    pub(crate) matrix: [f32; 6],
    pub(crate) clip: Option<Bounds>,
}

/// Render a region for reuse in vector documents. Use the same font as the containing page.
pub fn rasterize(
    font: &Font,
    bounds: Bounds,
    scale: u32,
    layers: &[Layer],
) -> Result<Raster, String> {
    paint(font, bounds, scale, layers, true)
}
pub(crate) fn paint(
    font: &Font,
    bounds: Bounds,
    scale: u32,
    layers: &[Layer],
    fit: bool,
) -> Result<Raster, String> {
    let (w, h) = bounds.size();
    let s = scale as f32;
    let (width, height) = ((w * s).ceil() as u32, (h * s).ceil() as u32);
    if !bounds.is_finite()
        || width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(
            "PNG writer: invalid dimensions or image exceeds 64 megapixels".into(),
        );
    }
    let mut pixels =
        sk::Pixmap::new(width, height).ok_or("PNG writer: invalid canvas")?;
    let (sx, sy) = if fit {
        (width as f32 / w, height as f32 / h)
    } else {
        (s, s)
    };
    let transform =
        Transform::from_row(sx, 0., 0., -sy, -sx * bounds.min.x, sy * bounds.max.y);
    for layer in layers {
        layer.draw(&mut pixels, transform, font)?;
    }
    Ok(Raster::new(bounds, pixels))
}
/// Borrowed data in figure coordinates. Layers are painted from back to front.
pub enum Layer<'a> {
    /// A positioned image with its own sampling and clip.
    Image(&'a Raster),
    /// Composite into transparent pixels first, then apply opacity once.
    Group {
        /// Opacity of the composite, from 0 (transparent) to 1 (opaque).
        opacity: f32,
        /// Child layers in paint order, starting with a transparent background.
        layers: &'a [Layer<'a>],
    },
    /// Ordinary IR, including nested clips.
    Items(&'a [Item]),
    /// Unpremultiplied RGBA8 rows, top first, sampled by nearest neighbour.
    Raster {
        /// Target rectangle in logical pixels, with the first row at `bounds.max.y`.
        bounds: Bounds,
        /// Source pixels per row, independent of the target width.
        width: u32,
        /// Number of source rows.
        height: u32,
        /// Exactly `4 * width * height` bytes, with no padding between rows.
        rgba: &'a [u8],
    },
    /// Filled circles in input order with an optional rectangular clip.
    Points {
        /// Center of each disk in figure coordinates.
        centers: &'a [P],
        /// Positive radius shared by all disks, in logical pixels.
        radius: f32,
        /// Fill applied to each disk, including overlaps.
        color: Rgba,
        /// Limit the painted portions of the disks to this rectangle.
        clip: Option<Bounds>,
    },
}
fn rect(b: Bounds) -> Result<sk::Rect, String> {
    sk::Rect::from_ltrb(b.min.x, b.min.y, b.max.x, b.max.y)
        .filter(|r| r.width() > 0. && r.height() > 0. && b.is_finite())
        .ok_or_else(|| "PNG writer: invalid layer bounds".into())
}
impl Layer<'_> {
    pub(crate) fn draw(
        &self,
        pixels: &mut sk::Pixmap,
        t: Transform,
        font: &Font,
    ) -> Result<(), String> {
        match *self {
            Self::Group { opacity, layers } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("Group opacity must be in [0, 1]".into());
                }
                let mut isolated = sk::Pixmap::new(pixels.width(), pixels.height())
                    .ok_or("Invalid group dimensions")?;
                for layer in layers {
                    layer.draw(&mut isolated, t, font)?;
                }
                pixels.draw_pixmap(
                    0,
                    0,
                    isolated.as_ref(),
                    &sk::PixmapPaint {
                        opacity,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
            Self::Items(items) => {
                if !items.iter().all(crate::ir::geometry_is_finite) {
                    return Err("PNG writer: non-finite geometry".into());
                }
                Canvas {
                    pixels,
                    transform: t,
                    mask: None,
                }
                .draw(items, font, Default::default())?;
            }
            Self::Raster {
                bounds,
                width,
                height,
                rgba,
            } => {
                Layer::Image(&Raster::from_rgba(bounds, width, height, rgba)?)
                    .draw(pixels, t, font)?;
            }
            Self::Image(r) => {
                let [a, b, c, d, e, f] = r.matrix;
                let transform = t
                    .pre_concat(Transform::from_row(a, b, c, d, e, f))
                    .pre_translate(r.bounds.min.x, r.bounds.max.y)
                    .pre_scale(
                        r.bounds.size().0 / r.pixels.width() as f32,
                        -r.bounds.size().1 / r.pixels.height() as f32,
                    );
                let mut mask = None;
                if let Some(bounds) = r.clip {
                    let mut m = sk::Mask::new(pixels.width(), pixels.height())
                        .ok_or("Invalid clip dimensions")?;
                    m.fill_path(
                        &PathBuilder::from_rect(rect(bounds)?),
                        sk::FillRule::Winding,
                        true,
                        t,
                    );
                    mask = Some(m);
                }
                let paint = sk::PixmapPaint {
                    quality: if r.smooth {
                        sk::FilterQuality::Bilinear
                    } else {
                        sk::FilterQuality::Nearest
                    },
                    ..Default::default()
                };
                pixels.draw_pixmap(
                    0,
                    0,
                    r.pixels.as_ref(),
                    &paint,
                    transform,
                    mask.as_ref(),
                );
            }
            Self::Points {
                centers,
                radius,
                color,
                clip,
            } => {
                if !radius.is_finite()
                    || radius <= 0.
                    || !centers.iter().all(|p| crate::ir::point_is_finite(*p))
                {
                    return Err("PNG writer: invalid point radius or position".into());
                }
                let mask = if let Some(b) = clip {
                    let mut mask = sk::Mask::new(pixels.width(), pixels.height())
                        .ok_or("PNG writer: invalid clip")?;
                    mask.fill_path(
                        &PathBuilder::from_rect(rect(b)?),
                        sk::FillRule::Winding,
                        true,
                        t,
                    );
                    Some(mask)
                } else {
                    None
                };
                let circle = path(&Item::Circle {
                    center: P::new(0., 0.),
                    r: radius,
                    style: Style::default(),
                })?;
                let paint = ink(color);
                for p in centers {
                    pixels.fill_path(
                        &circle,
                        &paint,
                        sk::FillRule::Winding,
                        t.pre_translate(p.x, p.y),
                        mask.as_ref(),
                    )
                }
            }
        }
        Ok(())
    }
}

impl Raster {
    pub(super) fn new(bounds: Bounds, pixels: sk::Pixmap) -> Self {
        Self {
            bounds,
            pixels,
            smooth: false,
            matrix: [1., 0., 0., 1., 0., 0.],
            clip: None,
        }
    }
    /// Keep the original RGBA8 resolution. Rows start at the top.
    pub fn from_rgba(
        bounds: Bounds,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Self, String> {
        rect(bounds)?;
        let len = u64::from(width) * u64::from(height);
        if len == 0 || len > MAX_PIXELS || rgba.len() != len as usize * 4 {
            return Err("PNG writer: invalid raster size or RGBA length".into());
        }
        let mut image =
            sk::Pixmap::new(width, height).ok_or("PNG writer: invalid raster")?;
        for (p, c) in image.pixels_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
            *p = sk::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
        }

        Ok(Self::new(bounds, image))
    }
    /// Select bilinear PNG sampling and request viewer interpolation for SVG/PDF.
    pub fn interpolate(mut self, smooth: bool) -> Self {
        self.smooth = smooth;
        self
    }
    /// Replace placement. Reflect first, then rotate counterclockwise about the
    /// image center. The optional clip stays in page coordinates.
    pub fn place(
        mut self,
        degrees: f32,
        flip_x: bool,
        flip_y: bool,
        clip: Option<Bounds>,
    ) -> Result<Self, String> {
        if let Some(b) = clip {
            rect(b)?;
        }
        let (w, h) = self.bounds.size();
        let (x, y) = (self.bounds.min.x + w / 2., self.bounds.min.y + h / 2.);
        let (s, c) = degrees.to_radians().sin_cos();
        let (a, b) = if flip_x { (-c, -s) } else { (c, s) };
        let (u, v) = if flip_y { (s, -c) } else { (-s, c) };
        self.matrix = [a, b, u, v, x - a * x - u * y, y - b * x - v * y];
        if !self.matrix.iter().all(|v| v.is_finite()) {
            return Err("Invalid image placement".into());
        }
        self.clip = clip;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Bounds {
        Bounds {
            min: P::new(2., 4.),
            max: P::new(6., 6.),
        }
    }

    #[test]
    fn rgba_is_premultiplied_once_and_truncated_rows_are_rejected() {
        let r = Raster::from_rgba(area(), 2, 1, &[255, 0, 0, 128, 255, 255, 255, 0])
            .unwrap();
        assert_eq!(r.pixels.data(), [128, 0, 0, 128, 0, 0, 0, 0]);
        assert!(Raster::from_rgba(area(), 2, 1, &[255; 7]).is_err());
        assert!(Raster::from_rgba(area(), u32::MAX, u32::MAX, &[]).is_err());
        assert!(Raster::from_rgba(Bounds::ORIGIN, 1, 1, &[0; 4]).is_err());
    }

    #[test]
    fn rotation_and_reflection_leave_the_image_center_fixed() {
        let image = || Raster::from_rgba(area(), 1, 1, &[255; 4]).unwrap();
        for (x, y) in [(true, false), (false, true), (true, true), (false, false)] {
            let r = image().place(90., x, y, Some(area())).unwrap();
            let [a, b, c, d, e, f] = r.matrix;
            assert!((4. * a + 5. * c + e - 4.).abs() < 1e-5);
            assert!((4. * b + 5. * d + f - 5.).abs() < 1e-5);
            assert_eq!(b.is_sign_negative(), x);
            assert_eq!(c.is_sign_positive(), y);
        }
        assert!(image().place(f32::NAN, false, false, None).is_err());
        assert!(
            image()
                .place(0., false, false, Some(Bounds::ORIGIN))
                .is_err()
        );
    }

    #[test]
    fn invalid_layers_report_their_own_errors() {
        let layer_error = |layer| {
            rasterize(Font::builtin(), area(), 1, &[layer])
                .err()
                .unwrap()
        };
        assert!(
            layer_error(Layer::Group {
                opacity: 1.1,
                layers: &[]
            })
            .contains("opacity")
        );
        for (radius, p) in [(0., P::new(0., 0.)), (1., P::new(f32::NAN, 1.))] {
            let centers = [p];
            let layer = Layer::Points {
                centers: &centers,
                radius,
                color: Rgba::rgb(0., 0., 0.),
                clip: None,
            };
            assert!(
                rasterize(Font::builtin(), area(), 1, &[layer])
                    .err()
                    .unwrap()
                    .contains("radius or position")
            );
        }
    }

    #[test]
    fn raw_and_reusable_images_map_the_same_top_row_on_an_offset_canvas() {
        let font = Font::builtin();
        let b = area();
        let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
        let raw = Layer::Raster {
            bounds: b,
            width: 1,
            height: 2,
            rgba: &rgba,
        };
        let original = Raster::from_rgba(b, 1, 2, &rgba).unwrap();
        let direct = rasterize(font, b, 1, &[raw]).unwrap();
        let copy = rasterize(font, b, 1, &[Layer::Image(&original)]).unwrap();
        assert_eq!(direct.pixels.data(), copy.pixels.data());
        assert_eq!(copy.pixels.pixel(1, 0).unwrap().red(), 255);
        assert_eq!(copy.pixels.pixel(2, 1).unwrap().blue(), 255);
        let clip = Bounds {
            min: P::new(4., 4.),
            max: b.max,
        };
        let flipped = original.place(0., false, true, Some(clip)).unwrap();
        let result = rasterize(font, b, 1, &[Layer::Image(&flipped)]).unwrap();
        assert_eq!(result.pixels.pixel(1, 0).unwrap().alpha(), 0);
        assert_eq!(result.pixels.pixel(2, 0).unwrap().blue(), 255);
        assert_eq!(result.pixels.pixel(2, 1).unwrap().red(), 255);
    }

    #[test]
    fn interpolation_blends_only_the_samples_straddling_the_color_boundary() {
        let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
        let draw = |smooth| {
            let r = Raster::from_rgba(area(), 2, 1, &rgba)
                .unwrap()
                .interpolate(smooth);
            rasterize(Font::builtin(), area(), 4, &[Layer::Image(&r)])
                .unwrap()
                .pixels
        };
        let nearest = draw(false);
        let smooth = draw(true);
        for (x, red) in [(7, 255), (8, 0)] {
            assert_eq!(nearest.pixel(x, 3).unwrap().red(), red);
            let mixed = smooth.pixel(x, 3).unwrap();
            assert!(mixed.red() > 80 && mixed.blue() > 80);
            assert_eq!(mixed.alpha(), 255);
        }
        assert_eq!(nearest.pixel(3, 3), smooth.pixel(3, 3));
    }

    #[test]
    fn item_and_point_layers_are_clipped_before_group_opacity() {
        let b = area();
        let items = [Item::Rect {
            min: b.min,
            max: b.max,
            radius: 0.,
            style: Style {
                fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
                ..Default::default()
            },
        }];
        let centers = [P::new(4., 5.)];
        let layers = [
            Layer::Items(&items),
            Layer::Points {
                centers: &centers,
                radius: 3.,
                color: Rgba::rgb(0., 0., 1.),
                clip: Some(Bounds {
                    min: b.min,
                    max: P::new(4., 6.),
                }),
            },
        ];
        let r = rasterize(
            Font::builtin(),
            b,
            1,
            &[Layer::Group {
                layers: &layers,
                opacity: 0.5,
            }],
        )
        .unwrap();
        for (x, red, blue) in [(0, 0, 128), (3, 128, 0)] {
            let c = r.pixels.pixel(x, 1).unwrap();
            assert_eq!((c.red(), c.blue(), c.alpha()), (red, blue, 128));
        }
    }
}
