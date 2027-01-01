//! Build and move a batch or a row through the public IR interface.
use helixdraw_ir::{
    Item, MarkerKind, MarkerOutline, MarkerRaster, Markers, OutlineCommand, P, Rgba,
    Seg, Style, geometry_is_finite,
};

const INK: Rgba = Rgba::rgb(0.1, 0.2, 0.3);

fn outline() -> MarkerKind {
    MarkerKind::Outline(Box::new(MarkerOutline {
        cmds: vec![
            OutlineCommand::Move(P::new(-1., 0.)),
            OutlineCommand::Line(P::new(1., 0.)),
        ],
        style: Style {
            stroke: Some(INK),
            ..Style::default()
        },
        lx: 1.,
        ax: 0.,
        slant: 0.,
        ex: (0., 1.),
        ey: (-1., 0.),
    }))
}

#[test]
fn translation_moves_the_shared_outline_extremes_but_keeps_source_and_order() {
    let mut batch = Markers::new(
        vec![P::new(5., -3.), P::new(0., 8.)],
        outline(),
        Some(MarkerRaster {
            scale: 3,
            line: 4,
            col: 5,
        }),
    );
    batch.translate(P::new(1., 2.));
    let request = batch.request().unwrap();
    assert_eq!(
        (batch.raster_scale(), request.line, request.col),
        (Some(3), 4, 5)
    );
    let ends = |item: Item| {
        let Item::Path { subpaths, style } = item else {
            panic!("missing outline")
        };
        assert_eq!(style.stroke, Some(INK));
        let path = &subpaths[0];
        let Seg::Line(end) = path.segs[0] else {
            panic!("missing line")
        };
        (path.start, end)
    };
    assert_eq!(
        batch.paths().map(ends).collect::<Vec<_>>(),
        [
            (P::new(6., -2.), P::new(6., 0.)),
            (P::new(1., 9.), P::new(1., 11.))
        ]
    );
    assert_eq!(
        batch.extremes().unwrap().map(ends),
        [
            (P::new(1., -2.), P::new(1., 0.)),
            (P::new(6., 9.), P::new(6., 11.))
        ]
    );
    assert!(geometry_is_finite(&Item::Markers(Box::new(batch))));
    let empty = Markers::new(vec![], outline(), None);
    assert!(empty.extremes().is_none());
    assert_eq!(empty.paths().len(), 0);
}
