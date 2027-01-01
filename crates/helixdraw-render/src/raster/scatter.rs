//! Paint one scatter image at a time on vector export.
use super::{Canvas, Raster, Transform, sk};
use crate::{Font, ir::Markers};
use helixdraw_geometry::scatter::{ClipBounds, Region};

pub(crate) fn paint(
    batch: &Markers,
    font: &Font,
    region: Region,
) -> Result<Raster, String> {
    let Region {
        bounds,
        width,
        height,
    } = region;
    let mut pixels =
        sk::Pixmap::new(width, height).ok_or("Invalid scatter raster canvas")?;
    let (w, h) = bounds.size();
    let (sx, sy) = (width as f32 / w, height as f32 / h);
    let transform =
        Transform::from_row(sx, 0., 0., -sy, -sx * bounds.min.x, sy * bounds.max.y);
    Canvas {
        pixels: &mut pixels,
        transform,
        mask: None,
    }
    .markers(batch, font, ClipBounds::new(bounds))?;
    Ok(Raster::new(bounds, pixels).interpolate(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{Bounds, Disks, MarkerKind, P, Paint, Rgba, Style};

    #[test]
    fn scatter_crops_in_logical_coordinates_and_maps_north_to_the_first_row() {
        let batch = Markers::new(
            vec![P::new(7., 12.), P::new(25., 80.)],
            MarkerKind::Circles(Box::new(Disks {
                radius: 1.,
                radii: None,
                colors: None,
                style: Style {
                    fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
                    ..Style::default()
                },
            })),
            None,
        );
        let bounds = Bounds {
            min: P::new(5., 5.),
            max: P::new(9., 13.),
        };
        let raster = paint(
            &batch,
            Font::builtin(),
            Region {
                bounds,
                width: 8,
                height: 16,
            },
        )
        .unwrap();
        assert!(raster.smooth);
        assert_eq!(raster.bounds, bounds);
        assert_eq!(raster.pixels.pixel(4, 2).unwrap().red(), 255);
        assert_eq!(raster.pixels.pixel(4, 14).unwrap().alpha(), 0);
    }
}
