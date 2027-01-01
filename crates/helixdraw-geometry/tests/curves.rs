//! Measure constructed curves after turning them into drawing items.
use helixdraw_geometry::{
    P, Seg, geom,
    ir::{Item, Style},
};

fn resolve(start: P, segments: Vec<Seg>, closed: bool) -> geom::Path {
    geom::resolve(&Item::path(start, segments, closed, Style::default())).unwrap()
}

#[test]
fn trimming_a_loop_follows_the_curve_even_when_its_chord_is_zero() {
    let p = P::new(3., 4.);
    let c1 = P::new(15., 20.);
    let c2 = P::new(-9., 20.);
    let curve = |(a, c1, c2, b)| resolve(a, vec![Seg::Curve { c1, c2, to: b }], false);
    let path = curve((p, c1, c2, p));
    let half = geom::length(&path) * 0.5;
    for far in [false, true] {
        let kept = curve(geom::sub_cubic(p, c1, c2, p, half, far));
        assert!((geom::length(&kept) - half).abs() < 0.01);
        let cut = geom::at(&kept, if far { 1. } else { 0. }).unwrap();
        assert!((cut.p.x - 3.).abs() < 1e-4 && (cut.p.y - 16.).abs() < 1e-4);
        assert!(cut.tangent.0 < -0.999 && cut.tangent.1.abs() < 1e-4);
    }
}

#[test]
fn rounded_polyline_matches_a_rectangle_with_circular_corners() {
    let points = [
        P::new(-4., -2.),
        P::new(26., -2.),
        P::new(26., 10.),
        P::new(-4., 10.),
    ];
    let (start, segments) = geom::rounded(&points, true, &[3.; 4]).unwrap();
    let built = resolve(start, segments, true);
    let rect = geom::resolve(&Item::Rect {
        min: points[0],
        max: points[2],
        radius: 3.,
        style: Style::default(),
    })
    .unwrap();
    assert!(built.closed);
    assert!((geom::length(&built) - geom::length(&rect)).abs() < 0.01);
    // The rectangle starts at the first arc, after the bottom edge.
    let bottom = 30. - 2. * 3.;
    let total = geom::length(&built);
    for i in 0..64 {
        let t = i as f32 / 64.;
        let a = geom::at_distance(&built, (t * total + bottom) % total).unwrap();
        let b = geom::at(&rect, t).unwrap();
        assert!(
            (a.p.x - b.p.x).hypot(a.p.y - b.p.y) < 0.01,
            "{t}: {a:?} {b:?}"
        );
        assert!(a.tangent.0 * b.tangent.0 + a.tangent.1 * b.tangent.1 > 0.9999);
    }

    let err = geom::rounded(&points, true, &[0., 6., 7., 0.]).unwrap_err();
    assert_eq!((err.from, err.to), (points[1], points[2]));
    assert_eq!((err.len, err.need, err.head, err.tail), (12., 13., 6., 7.));
}
