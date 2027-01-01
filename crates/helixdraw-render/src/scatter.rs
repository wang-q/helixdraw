//! Resolve each marker batch at its position in a vector document.
use crate::{
    ClipBounds, Font,
    ir::{Item, Markers},
};
use std::borrow::Cow;

#[derive(Default)]
pub(crate) struct Scatter {
    #[cfg(feature = "png")]
    budget: helixdraw_geometry::scatter::RasterBudget,
}

pub(crate) enum Batch<I> {
    Paths(I),
    #[cfg(feature = "png")]
    Image(Option<crate::raster::Raster>),
}

impl Scatter {
    /// Remeasure in the current clip. A host can move a batch after compilation.
    pub(crate) fn export<'a>(
        &mut self,
        batch: &'a Markers,
        font: &'a Font,
        clip: ClipBounds,
    ) -> Result<Batch<impl Iterator<Item = Item> + use<'a>>, Cow<'static, str>> {
        match batch.raster_scale() {
            None => Ok(Batch::Paths(clip.paths(batch, font))),
            #[cfg(not(feature = "png"))]
            Some(_) => Err("Raster scatter requires the `png` feature".into()),
            #[cfg(feature = "png")]
            Some(scale) => {
                let region = self.budget.measure(batch, font, clip, scale)?;
                let image = region
                    .map(|r| crate::raster::paint_scatter(batch, font, r))
                    .transpose()?;
                Ok(Batch::Image(image))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{Bounds, Disks, MarkerKind, P, Paint, Rgba, Style};

    fn series(scale: Option<u32>) -> Markers {
        Markers::new(
            vec![P::new(20., 2.), P::new(-0.5, 2.), P::new(3., 4.)],
            MarkerKind::Circles(Box::new(Disks {
                radius: 1.,
                radii: None,
                colors: None,
                style: Style {
                    fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
                    ..Style::default()
                },
            })),
            scale.map(|scale| crate::ir::MarkerRaster {
                scale,
                line: 1,
                col: 1,
            }),
        )
    }

    #[test]
    fn vector_export_keeps_partial_disks_in_original_order() {
        let batch = series(None);
        let clip = ClipBounds::new(Bounds {
            min: P::new(0., 0.),
            max: P::new(6., 6.),
        });
        let centers = match Scatter::default()
            .export(&batch, Font::builtin(), clip)
            .unwrap()
        {
            Batch::Paths(paths) => paths
                .map(|item| {
                    let Item::Circle { center, .. } = item else {
                        panic!("expected circle")
                    };
                    center
                })
                .collect::<Vec<_>>(),
            #[cfg(feature = "png")]
            Batch::Image(_) => panic!("unexpected rasterization"),
        };
        assert_eq!(centers, &batch.centers()[1..]);
    }

    #[test]
    fn explicit_raster_export_tracks_the_current_clip() {
        let mut exporter = Scatter::default();
        let batch = series(Some(2));
        let clip = ClipBounds::new(Bounds::point(P::new(3., 4.)).grow(2.));
        let export = exporter.export(&batch, Font::builtin(), clip);
        #[cfg(not(feature = "png"))]
        assert_eq!(
            export.err().unwrap(),
            "Raster scatter requires the `png` feature"
        );
        #[cfg(feature = "png")]
        {
            let Batch::Image(Some(image)) = export.unwrap() else {
                panic!("expected a visible raster");
            };
            assert_eq!(image.bounds, Bounds::point(P::new(3., 4.)).grow(1.5));
            assert_eq!((image.pixels.width(), image.pixels.height()), (6, 6));
            assert_eq!(image.pixels.pixel(3, 3).unwrap().red(), 255);
            let mut batch = batch;
            batch.translate(P::new(30., 0.));
            assert!(matches!(
                exporter.export(&batch, Font::builtin(), clip).unwrap(),
                Batch::Image(None)
            ));
        }
    }
}
