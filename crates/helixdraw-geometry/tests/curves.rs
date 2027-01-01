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

#[test]
fn rising_and_falling_quarters_join_at_a_level_peak() {
    let a = P::new(-8., -2.);
    let peak = P::new(0., 3.);
    let b = P::new(8., -2.);
    let wave = resolve(a, vec![geom::sine(a, peak), geom::cosine(peak, b)], false);
    let (start, arcs) = geom::parabola(a, b, peak);
    let parabola = resolve(start, arcs, false);
    let check = |path: &geom::Path, y_at: fn(f32) -> f32, tolerance: f32| {
        let middle = geom::at(path, 0.5).unwrap();
        assert!(middle.p.x.abs() < 1e-4 && (middle.p.y - 3.).abs() < 1e-4);
        assert!(middle.tangent.0 > 0.999 && middle.tangent.1.abs() < 1e-4);
        assert!(geom::at(path, 0.).unwrap().tangent.1 > 0.);
        assert!(geom::at(path, 1.).unwrap().tangent.1 < 0.);
        for i in 0..=16 {
            let p = geom::at(path, i as f32 / 16.).unwrap().p;
            let y = y_at(p.x);
            assert!((p.y - y).abs() < tolerance, "{p:?}, expected {y}");
        }
    };
    check(
        &wave,
        |x| -2. + 5. * (x * std::f32::consts::PI / 16.).cos(),
        0.02,
    );
    check(&parabola, |x| 3. - 5. * (x / 8.).powi(2), 1e-5);
}

#[test]
fn vertical_waves_keep_their_middle_crests_after_making_room_for_arrows() {
    let a = P::new(5., -8.);
    let b = P::new(5., 40.);
    let mut wave = geom::wave(a, b, 3., 8.).unwrap();
    let snake = geom::snake(a, b, 8., 8., 3.);
    let full = wave.clone();
    geom::ease_wave_ends(&mut wave, 8., 8., 4.);
    assert_eq!(&wave[..2], &[a, P::new(5., 0.)]);
    assert_eq!(&wave[wave.len() - 2..], &[P::new(5., 36.), b]);
    for points in [&full, &snake, &wave] {
        assert!(points.windows(2).all(|w| w[0].y < w[1].y));
        for (x, y) in [(2., 10.), (8., 14.), (2., 18.)] {
            assert!(points.iter().any(|p| (p.x - x).abs() < 1e-4 && p.y == y));
        }
    }
    let path = resolve(a, wave[1..].iter().copied().map(Seg::Line).collect(), false);
    assert!(geom::length(&path) > 48.);
    assert_eq!(geom::at(&path, 0.).unwrap().tangent, (0., 1.));
    assert_eq!(geom::at(&path, 1.).unwrap().tangent, (0., 1.));
    assert!(matches!(
        geom::wave(a, b, 1., 0.0001),
        Err(geom::NoWave::TooFine)
    ));
    assert!(matches!(
        geom::wave(a, b, -1., 1.),
        Err(geom::NoWave::NotAPositivePeriod)
    ));
    assert!(matches!(
        geom::wave(a, b, 1., f32::NAN),
        Err(geom::NoWave::NonFinite)
    ));
}

#[test]
fn mirror_a_short_brace_without_folding_its_shoulders() {
    let a = P::new(-4., 6.);
    let b = P::new(-4., 18.);
    for mirror in [false, true] {
        let (start, segments) = geom::brace(a, b, 5., 0.25, mirror);
        let path = resolve(start, segments, false);
        let sign = if mirror { 1. } else { -1. };
        let samples = geom::PathSampler::new(&path);
        let mut last = a;
        for i in 1..=32 {
            let p = samples.at_fraction(i as f32 / 32.).unwrap().p;
            assert!(p.y >= last.y);
            last = p;
        }
        let mut cusp = a;
        for seg in path.segs {
            geom::visit_extrema(seg, |p| {
                assert!((a.y..=b.y).contains(&p.y));
                assert!((p.x - a.x) * sign >= 0.);
                if (p.x - cusp.x) * sign > 0. {
                    cusp = p;
                }
            });
        }
        assert_eq!(cusp, a.shifted(sign * 5., 3.));
    }
}

#[test]
fn cuts_on_an_arc_and_a_shaft_respect_the_bending_end_only() {
    for sign in [1., -1.] {
        let arc = geom::resolve(&Item::Arc {
            center: P::new(0., 0.),
            r: 10.,
            from: 0.,
            to: sign * 90.,
            style: Style::default(),
        })
        .unwrap();
        for end in [false, true] {
            assert!((geom::curvature(&arc, end) - sign * 0.1).abs() < 0.0001);
        }
        let mut path = arc;
        let a = P::new(0., sign * 10.);
        path.segs.push(geom::Seg::Line {
            a,
            b: a.shifted(-12., 0.),
        });
        let total = geom::length(&path);
        let turn = 5. * std::f32::consts::PI;
        assert!((total - turn - 12.).abs() < 1e-5);
        assert_eq!(geom::curvature(&path, true), 0.);
        for (quick_start, quick_end) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let (from, to) =
                geom::arrow_cut_limits(&path, quick_start, quick_end, false);
            let expected = if quick_start { total } else { turn };
            assert!((from - expected).abs() < 1e-5);
            assert_eq!(to, if quick_end { total } else { 12. });
        }
    }
}

#[test]
fn easing_samples_count_toward_the_hard_point_limit() {
    // The uniform samples fit in both cases. The finer end samples tip the
    // longer wave over the 100,000-point limit.
    let short = geom::wave(P::new(0., 0.), P::new(3_122., 0.), 1., 1.).unwrap();
    assert!(short.len() > 3_122 * 32 && short.len() <= 100_000);
    assert!(matches!(
        geom::wave(P::new(0.0, 0.0), P::new(3_124.0, 0.0), 1.0, 1.0),
        Err(geom::NoWave::TooFine)
    ));
}

#[test]
fn wave_rejects_non_finite_inputs_and_overflow_during_sampling() {
    for (a, b, amplitude, wavelength) in [
        (P::new(0.0, 0.0), P::new(10.0, 0.0), f32::NAN, 2.0),
        (P::new(0.0, 0.0), P::new(10.0, 0.0), 2.0, f32::INFINITY),
        (P::new(f32::INFINITY, 0.0), P::new(10.0, 0.0), 2.0, 2.0),
        (P::new(-f32::MAX, 0.0), P::new(f32::MAX, 0.0), 2.0, 2.0),
        (P::new(0.0, f32::MAX), P::new(10.0, f32::MAX), f32::MAX, 2.0),
    ] {
        assert!(matches!(
            geom::wave(a, b, amplitude, wavelength),
            Err(geom::NoWave::NonFinite)
        ));
    }
}
