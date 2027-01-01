//! Intersections and closest approaches reported to geometry clients.
use helixdraw_geometry::{P, geom::meet};

#[test]
fn a_tangent_reports_one_contact_for_a_line_or_the_same_cubic() {
    let center = P::new(2., 5.);
    let controls = [-4., 0., 4., 8.].map(|x| P::new(x, 8.));
    let mut hits = vec![];
    let distance = meet::circle_cubic(center, 3., controls, |p| hits.push(p));
    assert_eq!(distance, 3.);
    assert_eq!(hits, [P::new(2., 8.)]);
    for (a, b) in [(controls[0], controls[3]), (controls[3], P::new(2., 8.))] {
        let mut line_hits = vec![];
        assert_eq!(
            meet::circle_line(center, 3., a, b, |p| line_hits.push(p)),
            distance
        );
        assert_eq!(line_hits, hits);
    }
}
