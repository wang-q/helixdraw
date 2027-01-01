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
