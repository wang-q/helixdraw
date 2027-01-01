//! Backend-neutral geometry for one path.
//!
//! An [`Item`] is the data; a [`Path`] is a derived view of it: segments, length,
//! and a point with a tangent at any fraction of the arc. The SVG and PDF
//! writers, and any other IR consumer, can use these points and directions
//! instead of interpreting arcs and curves themselves.
//!
//! All coordinates use the y-up IR convention. Writers handle any axis flip.

pub mod coordinates;
pub mod meet;
pub mod projection;
pub use helixdraw_ir::{ARROW_HEAD_HALF, head_len};

use crate::ir::{Item, P, Seg as IrSeg};

/// Samples used to measure a cubic Bézier and to invert its arc length.
const CUBIC_STEPS: usize = 64;

/// Samples taken inside each of a wave's two eases, so the last step is short
/// enough to read as the chord's own direction.
const EASE_STEPS: usize = 48;

/// Step into a cubic whose first derivative is zero at the point asked about,
/// to read the heading of the term that carries it. Only a direction is wanted;
/// the step never enters length or position.
const CUBIC_PROBE: f32 = 0.01;

/// One segment of a path, in source coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    /// Straight from `a` to `b`.
    Line {
        /// Start.
        a: P,
        /// End.
        b: P,
    },
    /// Cubic Bézier from `p0` to `p3`.
    Cubic {
        /// Start.
        p0: P,
        /// First control point.
        c1: P,
        /// Second control point.
        c2: P,
        /// End.
        p3: P,
    },
    /// Circular arc, from `from` through `sweep` degrees. A positive sweep turns
    /// counter-clockwise, a negative one clockwise; `arc` writes the sign, and a
    /// `wedge`'s inner arc runs back, so it is the negative of its outer arc.
    Arc {
        /// Centre.
        center: P,
        /// Radius.
        r: f32,
        /// Angle of the start point, in degrees.
        from: f32,
        /// Signed turn in degrees.
        sweep: f32,
    },
}

// Interior roots of the derivative of a scalar cubic in Bernstein form.
// Use the product of roots for the smaller one to avoid cancellation.
fn extrema([a, b, c, d]: [f64; 4]) -> impl Iterator<Item = f64> {
    let (u, v, w) = (b - a, c - b, d - c);
    let (aa, h) = (u - 2. * v + w, v - u);
    let disc = h * h - aa * u;
    let q = -h - disc.sqrt().copysign(h);
    [q / aa, u / q].into_iter().filter(|&t| t > 0. && t < 1.)
}

/// Visit both endpoints and every possible interior coordinate extremum.
/// Shared by the ink frame and PDF paint bounds.
pub fn visit_extrema(segment: Seg, mut add: impl FnMut(P)) {
    match segment {
        Seg::Line { a, b } => {
            add(a);
            add(b);
        }
        Seg::Cubic { p0, c1, c2, p3 } => {
            add(p0);
            add(p3);
            let xs = [p0, c1, c2, p3].map(|p| f64::from(p.x));
            let ys = [p0, c1, c2, p3].map(|p| f64::from(p.y));
            for t in extrema(xs).chain(extrema(ys)) {
                let u = 1. - t;
                let at = |[a, b, c, d]: [f64; 4]| {
                    (u * u * (u * a + 3. * t * b) + t * t * (3. * u * c + t * d)) as f32
                };
                add(P::new(at(xs), at(ys)));
            }
        }
        Seg::Arc {
            center,
            r,
            from,
            sweep,
        } => {
            let (from, sweep) = (f64::from(from), f64::from(sweep));
            let at = |angle: f64| {
                let (sin, cos) = angle.to_radians().sin_cos();
                P::new(center.x + r * cos as f32, center.y + r * sin as f32)
            };
            add(at(from));
            add(at(from + sweep));
            let start = from.min(from + sweep);
            for (angle, dx, dy) in
                [(0., r, 0.), (90., 0., r), (180., -r, 0.), (270., 0., -r)]
            {
                if (angle - start).rem_euclid(360.) <= sweep.abs() {
                    add(center.shifted(dx, dy));
                }
            }
        }
    }
}

/// A path as segments, plus the one edge that closes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Segments in travel order.
    pub segs: Vec<Seg>,
    /// Whether there is one more implicit segment from the last point back to
    /// the first. A zero-length closing edge is skipped by [`at`].
    pub closed: bool,
}

/// A point on a path and the unit tangent there.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// The point.
    pub p: P,
    /// Unit tangent in the direction of travel.
    pub tangent: (f32, f32),
}

/// One end of an open path, ready for an arrow head.
///
/// Source coordinates, y up, like every point in the IR. Only the point and the
/// heading are here: how big the head is belongs to the tip
/// ([`crate::ir::Tip::length`], [`crate::ir::Tip::width`]), and the default
/// head takes its two numbers from [`head_len`] and [`ARROW_HEAD_HALF`].
#[derive(Clone, Copy, Debug)]
pub struct End {
    /// The point the head points at.
    pub tip: P,
    /// Unit vector from the base of the head to its tip, pointing out of the
    /// path. `tip - dir * size` is the base of a head of that size.
    pub dir: (f32, f32),
}

/// Both ends of an open path. `arrow_ends` either gives both or neither: there
/// is no path with only one end, so neither field is optional.
#[derive(Clone, Copy, Debug)]
pub struct Ends {
    /// The start, pointing away from the path.
    pub start: End,
    /// The end, pointing away from the path.
    pub end: End,
}

fn closing_edge(path: &Path) -> Option<Seg> {
    if !path.closed {
        return None;
    }
    Some(Seg::Line {
        a: eval(path.segs.last()?, 1.0).0,
        b: eval(path.segs.first()?, 0.0).0,
    })
}

/// Cumulative arc lengths allow repeated samples in any order. Accumulate
/// in f64 so a long decorated path does not drift by whole pixels.
pub struct PathSampler<'a> {
    path: &'a Path,
    lengths: Vec<f64>,
    closing: Option<Seg>,
    /// Total length in logical pixels, including the closing edge if needed.
    pub total: f32,
}

impl<'a> PathSampler<'a> {
    /// Measure the segments once, retaining a borrow of the path.
    pub fn new(path: &'a Path) -> Self {
        let closing = closing_edge(path);
        let mut lengths = Vec::with_capacity(path.segs.len() + 2);
        let mut total = 0.;
        lengths.push(total);
        for seg in path.segs.iter().chain(&closing) {
            total += f64::from(seg_length(seg));
            lengths.push(total);
        }
        Self {
            path,
            lengths,
            closing,
            total: total as f32,
        }
    }

    /// Sample at a fraction of the total length. See [`at`] for boundary cases.
    pub fn at_fraction(&self, t: f32) -> Option<Hit> {
        if !t.is_finite() {
            return None;
        }
        self.at_distance(t.clamp(0.0, 1.0) * self.total)
    }

    /// Sample at a distance in logical pixels, clamping to the path ends.
    /// At a joint the incoming segment determines the tangent.
    pub fn at_distance(&self, distance: f32) -> Option<Hit> {
        if !distance.is_finite() || !self.total.is_finite() || self.total <= 0.0 {
            return None;
        }
        let target = if distance <= 0.0 || (self.path.closed && distance >= self.total) {
            0.0
        } else if distance >= self.total {
            *self.lengths.last()?
        } else {
            f64::from(distance)
        };
        // Skip leading zero-length segments. At a joint the incoming segment
        // supplies the tangent, even if zero-length segments follow it.
        let i = self
            .lengths
            .partition_point(|&end| end == 0.0 || end < target)
            - 1;
        let seg = self.path.segs.get(i).or(self.closing.as_ref())?;
        let start = self.lengths[i];
        let fraction = (target - start) / (self.lengths[i + 1] - start);
        let (p, tangent) = eval(seg, param_at(seg, fraction as f32));
        Some(Hit { p, tangent })
    }
}

/// Resolves an item into segments, or `None` for the items with no stroke
/// geometry (`point`, `text`, `math`).
///
/// The start of the returned path is its `t = 0`: for a rounded rectangle that
/// is `(max.x - r, min.y)`, for a square one `(min.x, min.y)`, for a circle
/// `(center.x + r, center.y)`. Labels placed along a path will depend on it.
pub fn resolve(item: &Item) -> Option<Path> {
    let path = match item {
        Item::Line { pts, closed, .. } => Path {
            segs: pts
                .windows(2)
                .map(|w| Seg::Line { a: w[0], b: w[1] })
                .collect(),
            closed: *closed,
        },
        Item::Curve { p0, c1, c2, p3, .. } => Path {
            segs: vec![Seg::Cubic {
                p0: *p0,
                c1: *c1,
                c2: *c2,
                p3: *p3,
            }],
            closed: false,
        },
        Item::Arc {
            center,
            r,
            from,
            to,
            ..
        } => Path {
            segs: vec![Seg::Arc {
                center: *center,
                r: *r,
                from: *from,
                sweep: sweep_of(*from, *to),
            }],
            closed: false,
        },
        // The outline is outer arc, the radial edge at `to`, the inner arc
        // running back, and the radial edge at `from` supplied by `closed`.
        Item::Wedge {
            center,
            inner,
            outer,
            from,
            to,
            ..
        } => {
            let span = to - from;
            Path {
                segs: vec![
                    Seg::Arc {
                        center: *center,
                        r: *outer,
                        from: *from,
                        sweep: span,
                    },
                    Seg::Line {
                        a: on_circle(*center, *outer, *from + span),
                        b: on_circle(*center, *inner, *to),
                    },
                    Seg::Arc {
                        center: *center,
                        r: *inner,
                        from: *to,
                        sweep: -span,
                    },
                ],
                closed: true,
            }
        }
        Item::Rect {
            min, max, radius, ..
        } => {
            // The path uses the rounded rectangle's clamping and corner order,
            // so every segment and `t = 0` agree with the drawn shape.
            let r = radius
                .min((max.x - min.x).abs() * 0.5)
                .min((max.y - min.y).abs() * 0.5);
            if r <= 0.0 {
                Path {
                    segs: vec![
                        Seg::Line {
                            a: *min,
                            b: P::new(max.x, min.y),
                        },
                        Seg::Line {
                            a: P::new(max.x, min.y),
                            b: *max,
                        },
                        Seg::Line {
                            a: *max,
                            b: P::new(min.x, max.y),
                        },
                    ],
                    closed: true,
                }
            } else {
                // Four quarter arcs joined by the three straight runs; the
                // bottom run is the closing edge.
                Path {
                    segs: vec![
                        Seg::Arc {
                            center: P::new(max.x - r, min.y + r),
                            r,
                            from: 270.0,
                            sweep: 90.0,
                        },
                        Seg::Line {
                            a: P::new(max.x, min.y + r),
                            b: P::new(max.x, max.y - r),
                        },
                        Seg::Arc {
                            center: P::new(max.x - r, max.y - r),
                            r,
                            from: 0.0,
                            sweep: 90.0,
                        },
                        Seg::Line {
                            a: P::new(max.x - r, max.y),
                            b: P::new(min.x + r, max.y),
                        },
                        Seg::Arc {
                            center: P::new(min.x + r, max.y - r),
                            r,
                            from: 90.0,
                            sweep: 90.0,
                        },
                        Seg::Line {
                            a: P::new(min.x, max.y - r),
                            b: P::new(min.x, min.y + r),
                        },
                        Seg::Arc {
                            center: P::new(min.x + r, min.y + r),
                            r,
                            from: 180.0,
                            sweep: 90.0,
                        },
                    ],
                    closed: true,
                }
            }
        }
        Item::Circle { center, r, .. } => Path {
            segs: vec![Seg::Arc {
                center: *center,
                r: *r,
                from: 0.0,
                sweep: 360.0,
            }],
            closed: true,
        },
        Item::Ellipse { center, rx, ry, .. } => {
            // Four cubic quarters, walked counter-clockwise from the east
            // point. `κ = 0.5522847` is the same number a rounded corner uses;
            // it puts the cubic within a fraction of a pixel of the ellipse.
            let k = 0.552_284_7;
            let at = |su: f32, sv: f32| P::new(center.x + su * rx, center.y + sv * ry);
            let p0 = at(1.0, 0.0);
            let p1 = at(0.0, 1.0);
            let p2 = at(-1.0, 0.0);
            let p3 = at(0.0, -1.0);
            Path {
                segs: vec![
                    Seg::Cubic {
                        p0,
                        c1: at(1.0, k),
                        c2: at(k, 1.0),
                        p3: p1,
                    },
                    Seg::Cubic {
                        p0: p1,
                        c1: at(-k, 1.0),
                        c2: at(-1.0, k),
                        p3: p2,
                    },
                    Seg::Cubic {
                        p0: p2,
                        c1: at(-1.0, -k),
                        c2: at(-k, -1.0),
                        p3,
                    },
                    Seg::Cubic {
                        p0: p3,
                        c1: at(k, -1.0),
                        c2: at(1.0, -k),
                        p3: p0,
                    },
                ],
                closed: true,
            }
        }
        Item::Path { subpaths, .. } => {
            // A path of one subpath is every statement but `paths`: its closing
            // edge stays the flag it has always been. With several, the pen
            // lifts between them, and a closing edge belongs to the subpath it
            // closes — so each is written out as the straight segment it is and
            // the item-wide flag goes away. `length` and `at` therefore count
            // only ink, and a jump between two subpaths costs nothing.
            let one = subpaths.len() == 1;
            let mut out = Vec::new();
            for sub in subpaths {
                let mut cur = sub.start;
                for seg in &sub.segs {
                    match seg {
                        IrSeg::Line(to) => {
                            out.push(Seg::Line { a: cur, b: *to });
                            cur = *to;
                        }
                        IrSeg::Curve { c1, c2, to } => {
                            out.push(Seg::Cubic {
                                p0: cur,
                                c1: *c1,
                                c2: *c2,
                                p3: *to,
                            });
                            cur = *to;
                        }
                    }
                }
                if sub.closed && !one {
                    out.push(Seg::Line {
                        a: cur,
                        b: sub.start,
                    });
                }
            }
            Path {
                segs: out,
                closed: one && subpaths[0].closed,
            }
        }
        // A clip is a mask, not a line to walk: its held items are the ones a
        // label could sit on, and they are resolved one by one.
        Item::Point { .. }
        | Item::Text { .. }
        | Item::Math { .. }
        | Item::Markers(_)
        | Item::Opacity { .. }
        | Item::Clip { .. } => {
            return None;
        }
    };
    Some(path)
}

/// Total arc length, including the closing edge of a closed path.
pub fn length(path: &Path) -> f32 {
    path.segs
        .iter()
        .chain(&closing_edge(path))
        .map(|seg| f64::from(seg_length(seg)))
        .sum::<f64>() as f32
}

/// How far an arrow can cut before the current shortening pass reaches an
/// unsupported part of the path. A polyline or quick cut can cross segments;
/// a curve-following cut stays within its endpoint curve.
pub fn arrow_cut_limits(
    path: &Path,
    quick_start: bool,
    quick_end: bool,
    linear_path: bool,
) -> (f32, f32) {
    let limit = |seg: &Seg| match *seg {
        Seg::Line { a, b } => dist(a, b),
        Seg::Cubic { .. } | Seg::Arc { .. } => seg_length(seg),
    };
    let total = length(path);
    let start = if quick_start || linear_path {
        total
    } else {
        path.segs.first().map(limit).unwrap_or(0.0)
    };
    let end = if quick_end || linear_path {
        total
    } else {
        path.segs.last().map(limit).unwrap_or(0.0)
    };
    (start, end)
}

/// Point and unit tangent at `t` in `0..=1` by arc length.
///
/// `t` is clamped to the ends. `None` when `t` is not finite, the measured path
/// length is not finite or has no length, or every segment is degenerate. A
/// zero-length segment in the middle is skipped, not fatal.
pub fn at(path: &Path, t: f32) -> Option<Hit> {
    PathSampler::new(path).at_fraction(t)
}

/// Point and unit tangent at an absolute distance along the path, in pixels.
///
/// The distance is clamped to the ends. `None` for the same reasons as [`at`].
pub fn at_distance(path: &Path, distance: f32) -> Option<Hit> {
    PathSampler::new(path).at_distance(distance)
}

/// The unit normal to a hit, to the left of its direction of travel.
pub fn normal(hit: &Hit) -> (f32, f32) {
    (-hit.tangent.1, hit.tangent.0)
}

/// One cycle is a positive and a negative half-wave. A length fixes its
/// pitch, while a count fits the specified number of cycles to the interval.
pub enum Pitch {
    /// Fit this many complete cycles across the interval. Must be nonzero.
    Count(usize),
    /// Length of one cycle in logical pixels. Any partial last cycle is omitted.
    Length(f32),
}

/// Offset profile traced along a path by [`Pattern::sample`].
#[derive(PartialEq, Eq)]
pub enum PatternKind {
    /// Straight segments between alternating peaks.
    Zigzag,
    /// Sinusoidal offsets sampled sixteen times per cycle.
    Wave,
    /// Flat plateaus with transitions along the path normal.
    Square,
    /// Loops with displacement along both the tangent and the normal.
    Coil,
}

/// Decoration sampled over an interval of the original path's arc length.
pub struct Pattern {
    /// Profile of one cycle.
    pub kind: PatternKind,
    /// Nonempty sequence of normal displacements in logical pixels, repeated
    /// in order across successive half cycles.
    pub amplitudes: Vec<f32>,
    /// Number of cycles or spacing between repeats.
    pub pitch: Pitch,
    /// Starting fraction of total path length.
    pub start: f32,
    /// Ending fraction of total path length, before dropping any partial cycle.
    pub stop: f32,
    /// Connect the decorated interval to the original path endpoints.
    pub connect: bool,
}

impl Pattern {
    /// Walk the original path once, including its implicit closing edge.
    pub fn sample(
        &self,
        path: &Path,
        style: crate::ir::Style,
    ) -> Result<Item, &'static str> {
        let sampler = PathSampler::new(path);
        let total = sampler.total;
        if !total.is_finite() || total <= 0.0 {
            return Err("the path must have a positive finite length");
        }
        if self.amplitudes.is_empty() {
            return Err("a decoration needs at least one amplitude");
        }
        if !self.start.is_finite() || !self.stop.is_finite() {
            return Err("decoration interval endpoints must be finite");
        }
        let (cycles, stop) = match self.pitch {
            Pitch::Count(0) => return Err("a decoration needs at least one cycle"),
            Pitch::Count(n) => (n, self.stop),
            Pitch::Length(len) => {
                if !len.is_finite() || len <= 0. {
                    return Err("the pitch must be positive and finite");
                }
                // Allow for rounding when decimal endpoints fit an exact cycle count.
                let ratio = (self.stop - self.start) * total / len;
                let n = (ratio + 2.0 * f32::EPSILON * ratio).floor();
                if n < 1.0 {
                    return Err("no complete cycle fits the selected interval");
                }
                (n as usize, (self.start + n * len / total).min(self.stop))
            }
        };
        let steps = match self.kind {
            PatternKind::Wave => 16,
            PatternKind::Coil => 6,
            PatternKind::Square | PatternKind::Zigzag => 4,
        };
        if cycles > 100_000 / steps {
            return Err("more than 100,000 samples would be required");
        }
        let closed = path.closed && (self.connect || (self.start == 0.0 && stop == 1.0));
        if self.kind == PatternKind::Coil {
            let sub = self.coil(sampler, cycles, stop, closed)?;
            return Ok(Item::Path {
                subpaths: vec![sub],
                style,
            });
        }
        let count = cycles * steps;
        let mut pts = Vec::with_capacity(count + 4);
        let mut push = |t, offset| {
            let hit = sampler.at_fraction(t).ok_or("cannot sample the path")?;
            let (nx, ny) = normal(&hit);
            let p = P::new(hit.p.x + nx * offset, hit.p.y + ny * offset);
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err("sample coordinates must be finite");
            }
            pts.push(p);
            Ok(())
        };
        if self.connect && self.start > 0.0 {
            push(0.0, 0.0)?;
        }
        if self.kind == PatternKind::Square {
            // CeTZ path.typ:455: each plateau has two corners. Shared fractions
            // put both ends of a transition on the same normal.
            let seam = path.closed && self.start == 0.0 && stop == 1.0;
            if !seam {
                push(self.start, 0.0)?;
            }
            let mut start = self.start;
            for i in 0..cycles * 2 {
                let amp = self.amplitudes[i % self.amplitudes.len()];
                let offset = if i % 2 == 0 { amp } else { -amp };
                let end = if i + 1 == cycles * 2 {
                    stop
                } else {
                    (self.start
                        + (stop - self.start) * ((i + 1) as f32 / (cycles * 2) as f32))
                        .min(stop)
                };
                push(start, offset)?;
                push(end, offset)?;
                start = end;
            }
            if !seam {
                push(stop, 0.0)?;
            }
        } else {
            let half = steps / 2;
            for i in 0..count {
                let t = self.start + (stop - self.start) * (i as f32 / count as f32);
                let phase = i % half;
                let height = if phase == 0 {
                    0.0
                } else if self.kind == PatternKind::Wave {
                    (std::f32::consts::PI * phase as f32 / half as f32).sin()
                } else {
                    1.0
                };
                let amp = self.amplitudes[(i / half) % self.amplitudes.len()];
                push(
                    t.min(stop),
                    if i % steps < half {
                        height * amp
                    } else {
                        -height * amp
                    },
                )?;
            }
            push(stop, 0.0)?;
        }
        if self.connect && stop < 1.0 {
            push(1.0, 0.0)?;
        }
        Ok(Item::Line { pts, closed, style })
    }

    /// CeTZ path.typ:290–365 alternates a forward arch with a shorter return.
    /// Centre the return on the shared tangent so adjacent turns meet on bends.
    fn coil(
        &self,
        sampler: PathSampler<'_>,
        cycles: usize,
        stop: f32,
        closed: bool,
    ) -> Result<crate::ir::Subpath, &'static str> {
        let seam = closed && self.start == 0.0 && stop == 1.0;
        if seam && cycles == 1 {
            return Err("a closed coil needs at least two turns");
        }
        let quarter = (stop - self.start) * sampler.total / cycles as f32 / 4.0;
        let hit = |t| sampler.at_fraction(t).ok_or("cannot sample the path");
        let mut segs = Vec::with_capacity(cycles * 2 + 2);
        let lead = if self.connect && self.start > 0.0 {
            Some(hit(0.0)?.p)
        } else {
            None
        };
        let first = hit(self.start)?;
        let start = if seam {
            first
                .p
                .shifted(-quarter * first.tangent.0, -quarter * first.tangent.1)
        } else {
            first.p
        };
        if lead.is_some() {
            segs.push(IrSeg::Line(start));
        }
        let mut from = start;
        for i in 0..cycles {
            let last = i + 1 == cycles;
            let t = if last {
                stop
            } else {
                (self.start + (stop - self.start) * ((i + 1) as f32 / cycles as f32))
                    .min(stop)
            };
            let end = hit(t)?;
            let amp = |k: usize| self.amplitudes[(2 * i + k) % self.amplitudes.len()];
            if last && !seam {
                segs.push(coil_arch(from, end.p, amp(0))?);
            } else {
                let (dx, dy) = (quarter * end.tangent.0, quarter * end.tangent.1);
                let far = end.p.shifted(dx, dy);
                let near = end.p.shifted(-dx, -dy);
                segs.push(coil_arch(from, far, amp(0))?);
                segs.push(coil_arch(far, near, amp(1))?);
                from = near;
            }
        }
        if self.connect && stop < 1.0 {
            segs.push(IrSeg::Line(hit(1.0)?.p));
        }
        Ok(crate::ir::Subpath::new(lead.unwrap_or(start), segs, closed))
    }
}

/// For a symmetric cubic with parallel handles the midpoint rises by 3/4
/// of the handle length. Reversing the chord puts the return on the other side.
fn coil_arch(from: P, to: P, amplitude: f32) -> Result<IrSeg, &'static str> {
    let len = dist(from, to);
    if len == 0.0 || !len.is_finite() {
        return Err("coil endpoints must be distinct and finite");
    }
    let h = amplitude * (4.0 / 3.0);
    let dx = (from.y - to.y) / len * h;
    let dy = (to.x - from.x) / len * h;
    let c1 = from.shifted(dx, dy);
    let c2 = to.shifted(dx, dy);
    if !c1.is_finite() || !c2.is_finite() {
        return Err("coil control points must be finite");
    }
    Ok(IrSeg::Curve { c1, c2, to })
}

/// The part of a path between two arc-length distances, in pixels.
///
/// The result is open unless the whole of a closed path is asked for; a closed
/// path's closing edge is treated as an ordinary straight segment when only
/// part of it is kept. `None` when the path has no positive length, `stop` is
/// not after `start`, or every kept piece is degenerate.
pub fn slice(path: &Path, start: f32, stop: f32) -> Option<Path> {
    let sampler = PathSampler::new(path);
    let total = sampler.total;
    if !total.is_finite() || total <= 0.0 || !start.is_finite() || !stop.is_finite() {
        return None;
    }
    let start = start.clamp(0.0, total);
    let stop = stop.clamp(0.0, total);
    if stop - start <= 1e-6 {
        return None;
    }
    if path.closed && start == 0. && stop == total {
        return Some(path.clone());
    }
    let start = f64::from(start);
    let stop = if stop == total {
        *sampler.lengths.last()?
    } else {
        f64::from(stop)
    };
    let mut out = Vec::new();
    let segments = path.segs.iter().chain(&sampler.closing);
    for (seg, span) in segments.zip(sampler.lengths.windows(2)) {
        let lo = start.max(span[0]);
        let hi = stop.min(span[1]);
        if hi <= lo {
            continue;
        }
        let len = span[1] - span[0];
        let u0 = ((lo - span[0]) / len) as f32;
        let u1 = ((hi - span[0]) / len) as f32;
        if u0 <= 0.0 && u1 >= 1.0 {
            out.push(*seg);
        } else if let Some(piece) = slice_seg(seg, u0, u1) {
            out.push(piece);
        }
    }
    if out.is_empty() {
        return None;
    }
    Some(Path {
        segs: out,
        closed: false,
    })
}

fn slice_seg(seg: &Seg, u0: f32, u1: f32) -> Option<Seg> {
    let u0 = u0.clamp(0.0, 1.0);
    let u1 = u1.clamp(0.0, 1.0);
    if u1 <= u0 {
        return None;
    }
    match *seg {
        Seg::Line { a, b } => {
            let at = |u: f32| P::new(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u);
            Some(Seg::Line {
                a: at(u0),
                b: at(u1),
            })
        }
        Seg::Arc {
            center,
            r,
            from,
            sweep,
        } => Some(Seg::Arc {
            center,
            r,
            from: from + sweep * u0,
            sweep: sweep * (u1 - u0),
        }),
        Seg::Cubic { p0, c1, c2, p3 } => {
            let t0 = param_at(seg, u0);
            let t1 = param_at(seg, u1);
            cubic_part(p0, c1, c2, p3, t0, t1)
        }
    }
}

/// The cubic between two parameter values, by two de Casteljau splits.
fn cubic_part(p0: P, c1: P, c2: P, p3: P, t0: f32, t1: f32) -> Option<Seg> {
    if t1 <= t0 || t0 < 0.0 || t1 > 1.0 {
        return None;
    }
    let split = |p0: P, c1: P, c2: P, p3: P, t: f32| {
        let lerp = |a: P, b: P| P::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let (a, b, c) = (lerp(p0, c1), lerp(c1, c2), lerp(c2, p3));
        let (d, e) = (lerp(a, b), lerp(b, c));
        let mid = lerp(d, e);
        ((p0, a, d, mid), (mid, e, c, p3))
    };
    let right = split(p0, c1, c2, p3, t0).1;
    let v = if t0 >= 1.0 {
        0.0
    } else {
        (t1 - t0) / (1.0 - t0)
    };
    let (a, b, c, d) = split(right.0, right.1, right.2, right.3, v).0;
    Some(Seg::Cubic {
        p0: a,
        c1: b,
        c2: c,
        p3: d,
    })
}

/// The line a zigzag decoration puts in a path's place.
///
/// PGF's `zigzag` is a state machine of three states, half a segment each
/// (`pgflibrarydecorations.pathmorphing.code.tex:29-51`): the first lays a
/// vertex a quarter of a segment in, `amp` to the left of the path, and every
/// half segment after it lays another one on the other side. Once less than
/// half a segment is left the machine comes back to the path (`center finish`)
/// and runs on to its end (`final`).
///
/// `seg` and `amp` are the segment length and the amplitude in logical pixels;
/// TikZ starts them at 10pt and 2.5pt. `None` when the path has no finite
/// positive length, either parameter is not finite, or a generated point
/// overflows.
pub fn zigzag(path: &Path, seg: f32, amp: f32) -> Option<Vec<P>> {
    let sampler = PathSampler::new(path);
    let total = sampler.total;
    if !total.is_finite()
        || total <= 0.0
        || !seg.is_finite()
        || seg <= 0.0
        || !amp.is_finite()
    {
        return None;
    }
    let half = 0.5 * seg;
    if half <= 0.0 {
        return None;
    }
    let mut pts = vec![sampler.at_fraction(0.0)?.p];
    let mut walked = 0.0;
    let mut teeth = 0usize;
    while total - walked >= half {
        // The vertex sits a quarter of a segment into the state's width, and
        // the states alternate sides.
        let side = if teeth.is_multiple_of(2) { amp } else { -amp };
        let hit = sampler.at_fraction((walked + 0.25 * seg) / total)?;
        let point = P::new(
            hit.p.x - hit.tangent.1 * side,
            hit.p.y + hit.tangent.0 * side,
        );
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        pts.push(point);
        walked += half;
        teeth += 1;
    }
    // The tooth that does not fit comes back to the path, and then the path's
    // own end closes the drawing.
    for t in [walked / total, 1.0] {
        let p = sampler.at_fraction(t)?.p;
        if pts.last().is_none_or(|last| dist(*last, p) > 1e-4) {
            pts.push(p);
        }
    }
    Some(pts)
}

/// The sinusoid PGF's `snake` decoration walks along a pin's hairline.
///
/// `pgflibrarydecorations.pathmorphing.code.tex:162-207` builds the wave from
/// shaped eases: a quarter-wave up, alternating cosine/sine half-waves, and a
/// quarter-wave back to the path. Sampled densely, that is one sine of period
/// `seg` and height `amp`, eased to the straight line at both ends. `pre` is
/// the `pre length` the manual's pin example writes: that much of the line
/// stays straight before the first wave. Points are in source coordinates, the
/// offset along the segment's left normal; the first and last points sit on
/// the segment itself, so the tip and the words keep their ends.
pub fn snake(a: P, b: P, pre: f32, seg: f32, amp: f32) -> Vec<P> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 || seg <= 0.0 {
        return vec![a, b];
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let pre = pre.clamp(0.0, len);
    let wave = len - pre;
    // Sixteen samples per period: enough that the polyline the writer emits
    // reads as the library's smooth curve and not as a row of corners.
    let steps = ((wave / seg) * 16.0).ceil().max(2.0) as usize;
    let mut pts = Vec::with_capacity(steps + 2);
    pts.push(a);
    if pre > 0.0 {
        pts.push(P::new(a.x + ux * pre, a.y + uy * pre));
    }
    for i in 1..=steps {
        let s = pre + wave * (i as f32 / steps as f32);
        let x = a.x + ux * s;
        let y = a.y + uy * s;
        // Ease the height in over the first quarter-period and out over the
        // last, so the first and last wave meet the straight lead and the
        // word end without a kink.
        let ease = ((s - pre) / (0.25 * seg))
            .min(1.0)
            .min((wave - (s - pre)) / (0.25 * seg))
            .max(0.0);
        let off = amp * (2.0 * std::f32::consts::PI * (s - pre) / seg).sin() * ease;
        pts.push(P::new(x + nx * off, y + ny * off));
    }
    pts
}

/// Signed curvature at one end: positive where the path turns to its left as it
/// is travelled from its start to its end.
///
/// Read from three points a little inside the end rather than from the second
/// derivative of the last segment: a path may be a run of lines, cubics or
/// arcs, and one reading serves all of them. The step is a fraction of the
/// path with a ceiling, so a long curve is measured where the tip is going to
/// sit and a short one is not measured in noise.
pub fn curvature(path: &Path, end: bool) -> f32 {
    PathSampler::new(path).curvature(end)
}

impl PathSampler<'_> {
    pub(crate) fn curvature(&self, end: bool) -> f32 {
        // Three rounded samples of a very short straight shaft can look curved.
        if matches!(self.path.segs.as_slice(), [Seg::Line { .. }]) {
            return 0.0;
        }
        let total = self.total;
        if total <= 1e-3 {
            return 0.0;
        }
        let step = (0.02 * total).clamp(0.25, 1.0).min(total / 3.0);
        let f = step / total;
        let (a, b, c) = if end {
            (
                self.at_fraction(1.0 - 2.0 * f),
                self.at_fraction(1.0 - f),
                self.at_fraction(1.0),
            )
        } else {
            (
                self.at_fraction(0.0),
                self.at_fraction(f),
                self.at_fraction(2.0 * f),
            )
        };
        let (Some(a), Some(b), Some(c)) = (a, b, c) else {
            return 0.0;
        };
        // The circumcircle of three points in travel order: twice the area over
        // the product of the three sides.
        let (ab, bc, ac) = (dist(a.p, b.p), dist(b.p, c.p), dist(a.p, c.p));
        if ab < 1e-6 || bc < 1e-6 || ac < 1e-6 {
            return 0.0;
        }
        let cross =
            (b.p.x - a.p.x) * (c.p.y - b.p.y) - (b.p.y - a.p.y) * (c.p.x - b.p.x);
        2.0 * cross / (ab * bc * ac)
    }
}

/// The part of a cubic that is left when `d` of its arc length is given up at
/// one end, as the four points of a cubic on the same curve.
///
/// `far` cuts at the end the travel arrives at. TikZ's `flex` cuts the curve
/// itself rather than shifting the end along the tangent
/// (`pgfmanual-en-tikz-arrows.tex:1148-1152`), and a de Casteljau split is the
/// one cut that leaves a piece of the original curve instead of a lookalike:
/// the tangent and the curvature at the new end are the original's there.
pub fn sub_cubic(p0: P, c1: P, c2: P, p3: P, d: f32, far: bool) -> (P, P, P, P) {
    if d <= 0.0 {
        return (p0, c1, c2, p3);
    }
    let seg = Seg::Cubic { p0, c1, c2, p3 };
    let total = seg_length(&seg);
    if total <= 1e-6 {
        return (p0, c1, c2, p3);
    }
    let keep = (total - d.min(total * 0.999)).max(0.0);
    let u = if far {
        param_at(&seg, keep / total)
    } else {
        param_at(&seg, d / total)
    };
    // The six points of one split, by two rounds of lerp.
    let lerp = |a: P, b: P| P::new(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u);
    let (a, b, c) = (lerp(p0, c1), lerp(c1, c2), lerp(c2, p3));
    let (m0, m1) = (lerp(a, b), lerp(b, c));
    let mid = lerp(m0, m1);
    if far {
        (p0, a, m0, mid)
    } else {
        (mid, m1, c, p3)
    }
}

/// Both ends of an open path, pointing out of it.
///
/// Closed paths and paths without segments have no ends. Both ends of a
/// zero-length segment point up.
pub fn arrow_ends(path: &Path) -> Option<Ends> {
    if path.closed {
        return None;
    }
    PathSampler::new(path).arrow_ends()
}

impl PathSampler<'_> {
    pub(crate) fn arrow_ends(&self) -> Option<Ends> {
        if let (Some(end), Some(start)) = (self.at_fraction(1.0), self.at_fraction(0.0))
        {
            return Some(Ends {
                start: End {
                    tip: start.p,
                    dir: (-start.tangent.0, -start.tangent.1),
                },
                end: End {
                    tip: end.p,
                    dir: end.tangent,
                },
            });
        }
        // A subpath whose points all sit on one spot has no length, so `at` cannot
        // answer a tangent there. TikZ still puts tips at that spot, pointing
        // upward (`pgfmanual-en-tikz-arrows.tex:188-193`), and both ends of such a
        // path are that one point.
        let p = eval(self.path.segs.first()?, 0.0).0;
        let up = (0.0, 1.0);
        Some(Ends {
            start: End { tip: p, dir: up },
            end: End { tip: p, dir: up },
        })
    }
}

/// The sweep of an arc item, kept as written: a negative span turns the other
/// way round, which is what `arc(angle=[0,-90])` asks for.
fn sweep_of(from: f32, to: f32) -> f32 {
    to - from
}

/// An arc as the cubic pieces PGF hands the renderer, each `(p0, c1, c2, p3)`.
///
/// PGF cuts an arc into steps of at most 90° (`pgfcorepathconstruct.code.tex:302-330`)
/// and each step goes out as one `curveto` (`:861-880`): the handle of a piece
/// of angle θ is `4/3·tan(θ/4)·r`, which is `κ·r` for a quarter. No backend is
/// ever handed an arc by TikZ, so a circle inside a `paths` block drawn this way
/// is what TikZ would have drawn — the ellipse here has used the same four
/// quarters since it was added.
pub fn arc_cubics(center: P, r: f32, from: f32, sweep: f32) -> Vec<(P, P, P, P)> {
    if r <= 0.0 || sweep == 0.0 {
        return Vec::new();
    }
    let steps = ((sweep.abs() / 90.0).ceil() as usize).max(1);
    let step = sweep / steps as f32;
    // A handle is a length; the way the piece turns is `sign`, applied to the
    // tangent below. Taking the sign into the handle too would flip a
    // clockwise piece's control points into the other quadrant.
    let handle = (4.0 / 3.0) * (step.abs().to_radians() / 4.0).tan() * r;
    let sign = step.signum();
    let mut out = Vec::with_capacity(steps);
    for i in 0..steps {
        let (a0, a1) = (from + step * i as f32, from + step * (i + 1) as f32);
        let p0 = on_circle(center, r, a0);
        let p1 = on_circle(center, r, a1);
        // The tangent at angle a is `(-sin a, cos a)` walking counter-clockwise,
        // and its negative the other way.
        let t0 = (-a0.to_radians().sin() * sign, a0.to_radians().cos() * sign);
        let t1 = (-a1.to_radians().sin() * sign, a1.to_radians().cos() * sign);
        out.push((
            p0,
            P::new(p0.x + t0.0 * handle, p0.y + t0.1 * handle),
            P::new(p1.x - t1.0 * handle, p1.y - t1.1 * handle),
            p1,
        ));
    }
    out
}

/// The point at `degrees` on a circle.
fn on_circle(center: P, r: f32, degrees: f32) -> P {
    let a = degrees.to_radians();
    P::new(center.x + r * a.cos(), center.y + r * a.sin())
}

fn dist(a: P, b: P) -> f32 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// A unit vector, or `(0, 0)` when the input has no direction.
fn unit(dx: f32, dy: f32) -> (f32, f32) {
    // Round the norm once to f32 so native and WASM agree on short tangents.
    let len = f64::from(dx).hypot(f64::from(dy)) as f32;
    if len < 1e-6 {
        (0.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

fn seg_length(seg: &Seg) -> f32 {
    match *seg {
        Seg::Line { a, b } => dist(a, b),
        Seg::Arc { r, sweep, .. } => r.abs() * sweep.abs().to_radians(),
        Seg::Cubic { .. } => cubic_cumulative(seg).last().copied().unwrap_or(0.0),
    }
}

/// Point and unit tangent at parameter `u` in `0..=1` — the segment's own
/// parameter, not arc length.
fn eval(seg: &Seg, u: f32) -> (P, (f32, f32)) {
    match *seg {
        Seg::Line { a, b } => {
            let p = P::new(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u);
            (p, unit(b.x - a.x, b.y - a.y))
        }
        Seg::Arc {
            center,
            r,
            from,
            sweep,
        } => {
            let a = (from + sweep * u).to_radians();
            let sign = sweep.signum();
            let p = P::new(center.x + r * a.cos(), center.y + r * a.sin());
            (p, unit(-a.sin() * sign, a.cos() * sign))
        }
        Seg::Cubic { p0, c1, c2, p3 } => {
            let v = 1.0 - u;
            let p = cubic_point(p0, c1, c2, p3, u);
            // 3·(1−u)²·(c1−p0) + 6·(1−u)·u·(c2−c1) + 3·u²·(p3−c2)
            let dx = 3.0 * v * v * (c1.x - p0.x)
                + 6.0 * v * u * (c2.x - c1.x)
                + 3.0 * u * u * (p3.x - c2.x);
            let dy = 3.0 * v * v * (c1.y - p0.y)
                + 6.0 * v * u * (c2.y - c1.y)
                + 3.0 * u * u * (p3.y - c2.y);
            let tangent = match unit(dx, dy) {
                (0.0, 0.0) => cubic_heading(p0, c1, c2, p3, u, p),
                t => t,
            };
            (p, tangent)
        }
    }
}

/// The heading at `u` of a cubic whose first derivative vanishes there.
///
/// A cubic that starts at `c1 == p0` (or ends at `c2 == p3`) has no first
/// derivative at that end: the heading is the one of the next term, `c2 - c1`.
/// Use that term directly at an endpoint. Probing a fixed step along the
/// curve can point almost along the chord when the next handle is short.
/// The chord suffices if both handles collapse. Probe inside the segment
/// only for an interior cusp or a derivative below the unit threshold.
fn cubic_heading(p0: P, c1: P, c2: P, p3: P, u: f32, p: P) -> (f32, f32) {
    if (u == 0. && c1 == p0) || (u == 1. && c2 == p3) {
        return match unit(c2.x - c1.x, c2.y - c1.y) {
            (0., 0.) => unit(p3.x - p0.x, p3.y - p0.y),
            t => t,
        };
    }
    let probe = if u + CUBIC_PROBE <= 1.0 {
        u + CUBIC_PROBE
    } else {
        u - CUBIC_PROBE
    };
    let q = cubic_point(p0, c1, c2, p3, probe);
    let (dx, dy) = if probe > u {
        (q.x - p.x, q.y - p.y)
    } else {
        (p.x - q.x, p.y - q.y)
    };
    match unit(dx, dy) {
        (0.0, 0.0) => unit(p3.x - p0.x, p3.y - p0.y),
        t => t,
    }
}

fn cubic_point(p0: P, c1: P, c2: P, p3: P, u: f32) -> P {
    let v = 1.0 - u;
    let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
    P::new(
        a * p0.x + b * c1.x + c * c2.x + d * p3.x,
        a * p0.y + b * c1.y + c * c2.y + d * p3.y,
    )
}

/// Cumulative length at each of `CUBIC_STEPS + 1` samples; the last entry is
/// the whole segment.
fn cubic_cumulative(seg: &Seg) -> Vec<f32> {
    let Seg::Cubic { p0, c1, c2, p3 } = *seg else {
        return Vec::new();
    };
    let mut cum = Vec::with_capacity(CUBIC_STEPS + 1);
    let mut prev = p0;
    let mut total = 0.0;
    cum.push(0.0);
    for step in 1..=CUBIC_STEPS {
        let p = cubic_point(p0, c1, c2, p3, step as f32 / CUBIC_STEPS as f32);
        total += dist(prev, p);
        prev = p;
        cum.push(total);
    }
    cum
}

/// The segment parameter at arc-length fraction `s`, by inverting the
/// cumulative table.
fn param_at(seg: &Seg, s: f32) -> f32 {
    let s = s.clamp(0.0, 1.0);
    let Seg::Cubic { .. } = *seg else {
        return s;
    };
    let cum = cubic_cumulative(seg);
    let total = cum.last().copied().unwrap_or(0.0);
    if total <= 0.0 {
        return 0.0;
    }
    let target = s * total;
    for (i, pair) in cum.windows(2).enumerate() {
        if target <= pair[1] {
            let span = pair[1] - pair[0];
            let f = if span > 0.0 {
                (target - pair[0]) / span
            } else {
                0.0
            };
            return (i as f32 + f) / CUBIC_STEPS as f32;
        }
    }
    1.0
}

/// The handle of a quarter circle, `4/3·tan(π/8)`. TikZ's corners use the same
/// number (`pgfcorepathprocessing.code.tex:396-416`), which is why a right angle
/// comes out as the same curve in both.
pub const KAPPA: f32 = 0.552_284_7;

/// A corner too tight for the segments it joins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooShort {
    /// Vertex the segment leaves.
    pub from: P,
    /// Vertex it arrives at.
    pub to: P,
    /// How long the segment is.
    pub len: f32,
    /// How much the two ends want to cut, together.
    pub need: f32,
    /// How much the corner it leaves wants.
    pub head: f32,
    /// How much the corner it arrives at wants.
    pub tail: f32,
}

/// Cuts every corner of a polyline back by its own inset and joins the two cut
/// points with one cubic, so the corners come out round.
///
/// `inset` holds one number per **vertex**, ends included, though an open path
/// never rounds its two ends: there is no corner there. One number for every
/// corner is the same as handing in the same number for each; a path whose
/// corners differ is why the argument is a slice rather than a number.
///
/// An inset is how far each edge is shortened — TikZ's `rounded corners`
/// argument, not a radius: on a right angle the two are the same number, on any
/// other angle they are not, and the parameter that reads "how much of the corner
/// is gone" is the one that stays the same for every angle. The handles point at
/// the vertex, `κ` of the way, which is exactly a quarter circle on a right angle
/// and a fair approximation everywhere else.
///
/// Returns where the stroke now starts (the first cut point, which is not the
/// first vertex when the first corner is rounded) and the segments after it —
/// as IR segments rather than the view type above, because this *builds* a path
/// instead of reading one: whoever calls it is assembling an `Item::Path`.
pub fn rounded(
    pts: &[P],
    closed: bool,
    inset: &[f32],
) -> Result<(P, Vec<IrSeg>), TooShort> {
    let n = pts.len();
    let count = if closed { n } else { n - 1 };
    // Unit direction and length of segment i.
    let seg = |i: usize| -> (P, f32) {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = (dx * dx + dy * dy).sqrt();
        let u = if len > 0.0 {
            P::new(dx / len, dy / len)
        } else {
            P::new(0.0, 0.0)
        };
        (u, len)
    };
    // An open path never rounds its two ends: there is no corner there.
    let cut = |i: usize| closed || (i > 0 && i + 1 < n);
    let wants = |i: usize| {
        if cut(i) { inset[i] } else { 0.0 }
    };

    for i in 0..count {
        let (_, len) = seg(i);
        let j = (i + 1) % n;
        let (head, tail) = (wants(i), wants(j));
        let need = head + tail;
        if need > len + 1e-4 {
            return Err(TooShort {
                from: pts[i],
                to: pts[j],
                len,
                need,
                head,
                tail,
            });
        }
    }

    let start = if cut(0) {
        let (u, _) = seg(0);
        P::new(pts[0].x + u.x * inset[0], pts[0].y + u.y * inset[0])
    } else {
        pts[0]
    };
    let mut segs = Vec::with_capacity(count * 2);
    for i in 0..count {
        let (u, _) = seg(i);
        let j = (i + 1) % n;
        let v = pts[j];
        let b = if cut(j) {
            P::new(v.x - u.x * inset[j], v.y - u.y * inset[j])
        } else {
            v
        };
        segs.push(IrSeg::Line(b));
        // A corner asking for zero is TikZ's `sharp corners`: the vertex stays
        // a point of the polyline, with no degenerate curve on top of it.
        if cut(j) && inset[j] > 0.0 {
            let (un, _) = seg(j);
            let a = P::new(v.x + un.x * inset[j], v.y + un.y * inset[j]);
            segs.push(IrSeg::Curve {
                c1: P::new(b.x + KAPPA * (v.x - b.x), b.y + KAPPA * (v.y - b.y)),
                c2: P::new(a.x + KAPPA * (v.x - a.x), a.y + KAPPA * (v.y - a.y)),
                to: a,
            });
        }
    }
    Ok((start, segs))
}

/// Why a segment cannot be decorated with a wave.
#[derive(Debug, Clone, Copy)]
pub enum NoWave {
    /// Every period must be positive: an amplitude or a wavelength of zero is
    /// the straight line, and saying so twice is not a decoration.
    NotAPositivePeriod,
    /// An endpoint or parameter is not finite, or the generated points overflow.
    NonFinite,
    /// A wavelength far short of the chord would sample millions of points.
    TooFine,
}

/// A straight segment drawn as a wave — PGF's `snake` decoration.
///
/// `amplitude` is how far the crest sits off the chord, `wavelength` how much
/// chord one full sine takes. Whole wavelengths are used and the rest of the
/// chord is left straight, which is what the decoration does: it walks states of
/// a fixed width and falls through to `final` when what is left is too short.
///
/// Both ends are eased over PGF's `0.3125` of a wavelength — the initial state
/// climbs from the chord to the first crest, the end state comes back down — so
/// a head drawn here points along the chord instead of along a slope.
pub fn wave(a: P, b: P, amplitude: f32, wavelength: f32) -> Result<Vec<P>, NoWave> {
    if ![a.x, a.y, b.x, b.y, amplitude, wavelength]
        .iter()
        .all(|value| value.is_finite())
    {
        return Err(NoWave::NonFinite);
    }
    if amplitude <= 0.0 || wavelength <= 0.0 {
        return Err(NoWave::NotAPositivePeriod);
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let chord = (dx * dx + dy * dy).sqrt();
    if !chord.is_finite() {
        return Err(NoWave::NonFinite);
    }
    if chord <= 0.0 {
        return Err(NoWave::NotAPositivePeriod);
    }
    // Thirty-two samples per period: at a wavelength of a few pixels a polyline
    // is already smoother than the stroke that draws it.
    let periods = (chord / wavelength).floor();
    if periods < 1.0 {
        return Ok(vec![a, b]);
    }
    // Thirty-two samples per period, so a wavelength a hundred thousand times
    // shorter than the chord is already more points than a drawing needs.
    if !(periods * 32.0).is_finite() || periods * 32.0 > 100_000.0 {
        return Err(NoWave::TooFine);
    }
    let span = periods * wavelength;
    let ease = wavelength * 5.0 / 16.0;
    let steps = (periods * 32.0).ceil() as usize;
    let (ux, uy) = (dx / chord, dy / chord);
    // The normal is the one on the left of travel, the same side `above` uses.
    let (nx, ny) = (-uy, ux);
    // Samples along the chord: an even walk, plus a finer one inside each
    // ease. The fine ends matter because the head is aimed by the last step:
    // a coarse step there reads a slope the curve does not have.
    let mut along: Vec<f32> = (0..=steps)
        .map(|i| span * i as f32 / steps as f32)
        .collect();
    for k in 1..EASE_STEPS {
        let d = ease * k as f32 / EASE_STEPS as f32;
        along.push(d);
        along.push(span - d);
    }
    along.sort_by(|p, q| p.total_cmp(q));
    along.dedup_by(|p, q| (*p - *q).abs() < 1e-6);
    if along.len() > 100_000 {
        return Err(NoWave::TooFine);
    }
    let mut out = Vec::with_capacity(along.len() + 1);
    for s in along {
        let ramp = wave_ramp(s.min(span - s), ease);
        let off = amplitude * ramp * (std::f32::consts::TAU * s / wavelength).sin();
        out.push(P::new(a.x + ux * s + nx * off, a.y + uy * s + ny * off));
    }
    if out
        .iter()
        .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return Err(NoWave::NonFinite);
    }
    // Land exactly on the chord's two ends: the samples are floats, and the
    // last one is the point the next statement may name.
    out[0] = a;
    out.pop();
    out.push(b);
    Ok(out)
}

/// A sin² envelope has zero slope where it joins the chord and at full height.
fn wave_ramp(distance: f32, ease: f32) -> f32 {
    if distance >= ease {
        1.0
    } else {
        (1.0 - (std::f32::consts::PI * distance / ease).cos()) / 2.0
    }
}

/// Keep the full wave for measuring paths and marks. For the visible stroke,
/// return to the chord at the back of each head without shifting the crests.
pub fn ease_wave_ends(pts: &mut Vec<P>, period: f32, start: f32, end: f32) {
    if start == 0.0 && end == 0.0 {
        return;
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let chord = dx.hypot(dy);
    if start + end >= chord {
        pts.truncate(1);
        pts.push(b);
        return;
    }
    let (ux, uy) = (dx / chord, dy / chord);
    let ease = period * 5.0 / 16.0;
    pts.retain_mut(|p| {
        if *p == a || *p == b {
            return true;
        }
        let s = (p.x - a.x) * ux + (p.y - a.y) * uy;
        let left = if start > 0.0 { s - start } else { ease };
        let right = if end > 0.0 { chord - end - s } else { ease };
        let edge = left.min(right);
        if edge <= 0.0 {
            return false;
        }
        if edge < ease {
            let base = a.shifted(ux * s, uy * s);
            let ramp = wave_ramp(edge, ease);
            *p = base.shifted((p.x - base.x) * ramp, (p.y - base.y) * ramp);
        }
        true
    });
    if start > 0.0 {
        pts.insert(1, a.shifted(ux * start, uy * start));
    }
    if end > 0.0 {
        pts.insert(pts.len() - 1, b.shifted(-ux * end, -uy * end));
    }
}

/// One quarter turn of a sine, from `a` to `b`, the way PGF draws it.
///
/// `\pgfpathsine` (`basiclayer/pgfcorepathconstruct.code.tex:1331-1343`) maps
/// the interval `[0, π/2]` onto the vector `b - a` and carries it as one cubic
/// whose controls sit at `.326` and `.638` of the width, at `.512` and all of
/// the height — sloping at `a`, level at `b`. A sine is not a polynomial,
/// so unlike a parabola there is no exact cubic to write down; these are PGF's
/// numbers, kept so that a wave here lands where TikZ's wave lands.
pub fn sine(a: P, b: P) -> IrSeg {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    IrSeg::Curve {
        c1: P::new(a.x + 0.326 * dx, a.y + 0.512 * dy),
        c2: P::new(a.x + 0.638 * dx, a.y + dy),
        to: b,
    }
}

/// One quarter turn of a cosine, from `a` to `b`: [`sine`] with its ends
/// swapped, so the curve leaves `a` level and arrives at `b` on a slope.
/// Controls at `.362` and `.674` of the width (`pgfcorepathconstruct.code.tex:1356-1368`).
pub fn cosine(a: P, b: P) -> IrSeg {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    IrSeg::Curve {
        c1: P::new(a.x + 0.362 * dx, a.y),
        c2: P::new(a.x + 0.674 * dx, a.y + 0.488 * dy),
        to: b,
    }
}

/// A parabola through `a` and `b` whose bend is `apex`.
///
/// The bend is the point where the curve turns: its tangent there is
/// horizontal, which is what "a shifted and scaled `y = x²`" fixes. TikZ's
/// `parabola` starts with the bend at the old current point and lets a key move
/// it (`pgfmanual-en-tikz-paths.tex:693-705`). Each side of the bend is one
/// quadratic arc — a piece of a parabola, exactly — carried as the cubic it
/// lifts to, so the renderer has one kind of curve to draw.
///
/// When the bend is not the apex of a single parabola through both ends, the
/// two sides still meet there with a horizontal tangent: the drawing turns
/// smoothly, it just is two parabolas rather than one. TikZ leaves that to the
/// caller in the same words — a bend that no `a x² + b x + c` reaches "will not
/// be a parabola" (`:728`).
pub fn parabola(a: P, b: P, apex: P) -> (P, Vec<IrSeg>) {
    // The quadratic from an end to the bend has its control point half way
    // along the chord's horizontal and level with the bend: the tangents at the
    // two ends of a quadratic meet there. Read from the bend outward the two
    // control points swap, which is the same curve walked the other way.
    let toward_bend = |end: P| -> IrSeg {
        let q = P::new(0.5 * (end.x + apex.x), apex.y);
        IrSeg::Curve {
            c1: P::new(
                end.x + (2.0 / 3.0) * (q.x - end.x),
                end.y + (2.0 / 3.0) * (q.y - end.y),
            ),
            c2: P::new(apex.x + (2.0 / 3.0) * (q.x - apex.x), apex.y),
            to: apex,
        }
    };
    let from_bend = |end: P| -> IrSeg {
        let q = P::new(0.5 * (end.x + apex.x), apex.y);
        IrSeg::Curve {
            c1: P::new(apex.x + (2.0 / 3.0) * (q.x - apex.x), apex.y),
            c2: P::new(
                end.x + (2.0 / 3.0) * (q.x - end.x),
                end.y + (2.0 / 3.0) * (q.y - end.y),
            ),
            to: end,
        }
    };
    let mut segs = Vec::new();
    if a != apex {
        segs.push(toward_bend(a));
    }
    if b != apex {
        segs.push(from_bend(b));
    }
    if segs.is_empty() {
        // One point for start, bend and end: nothing to draw, but a path still
        // needs a segment to stand on.
        return (a, vec![IrSeg::Line(b)]);
    }
    (a, segs)
}

/// The four curves and two straight pieces of an interval brace, laid along
/// the chord from `a` to `b`.
///
/// PGF's `brace` decoration (`pgflibrarydecorations.pathreplacing.code.tex:140-176`)
/// draws it in six steps: a quarter turn off the start, a straight run along the
/// middle, two curves into the tip at half way, a run out of it, and a quarter
/// turn into the far end. The tip stands `amp` above the chord; the two
/// shoulders (`yc` at the near end, `xc` at the far one) are `amp` wide until
/// the chord is too short for both, and then they shrink to half of their share
/// of the length so the brace still fits. `aspect` is where the tip sits along
/// the chord, half by default.
///
/// The tip rises to the left of the direction of travel, the same side `bend`'s
/// positive `out` turns to; `mirror` puts it on the other side.
///
/// Returns the first point and the segments after it, as IR segments: this
/// assembles a path rather than reading one.
pub fn brace(a: P, b: P, amp: f32, aspect: f32, mirror: bool) -> (P, Vec<IrSeg>) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-6 || amp <= 0.0 {
        // Nothing to bow between, or nothing to bow by: the caller reports it.
        return (a, vec![IrSeg::Line(b)]);
    }
    let (ux, uy) = (dx / len, dy / len);
    let side = if mirror { -1.0 } else { 1.0 };
    let (nx, ny) = (-uy * side, ux * side);
    let at = |x: f32, y: f32| P::new(a.x + ux * x + nx * y, a.y + uy * x + ny * y);
    let aspect = aspect.clamp(0.0, 1.0);
    let mid = aspect * len;
    // PGF shrinks a shoulder to half its share of the chord when two amplitudes
    // would not fit (`:143-152`), so a short brace flattens instead of folding
    // over itself.
    let yc = if 2.0 * amp > aspect * len {
        0.5 * aspect * len
    } else {
        amp
    };
    let raw = aspect * len - len;
    let xc = if -2.0 * amp < raw { -0.5 * raw } else { amp };
    let half = 0.5 * amp;
    let segs = vec![
        IrSeg::Curve {
            c1: at(0.15 * yc, 0.3 * amp),
            c2: at(0.5 * yc, half),
            to: at(yc, half),
        },
        IrSeg::Line(at(mid - yc, half)),
        IrSeg::Curve {
            c1: at(mid - 0.5 * yc, half),
            c2: at(mid - 0.15 * yc, 0.7 * amp),
            to: at(mid, amp),
        },
        IrSeg::Curve {
            c1: at(mid + 0.15 * xc, 0.7 * amp),
            c2: at(mid + 0.5 * xc, half),
            to: at(mid + xc, half),
        },
        IrSeg::Line(at(len - xc, half)),
        IrSeg::Curve {
            c1: at(len - 0.5 * xc, half),
            c2: at(len - 0.15 * xc, 0.3 * amp),
            to: at(len, 0.0),
        },
    ];
    (a, segs)
}

mod construction;
pub use construction::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting_at_half_length_retains_the_original_tangent() {
        let (p, a, b, q) = (
            P::new(0., 0.),
            P::new(0., 8.),
            P::new(8., 8.),
            P::new(8., 0.),
        );
        let d = seg_length(&Seg::Cubic {
            p0: p,
            c1: a,
            c2: b,
            p3: q,
        }) / 2.;
        let first = sub_cubic(p, a, b, q, d, true);
        let last = sub_cubic(p, a, b, q, d, false);
        let middle = P::new(4., 6.);
        assert!(dist(first.3, middle) < 1e-4 && dist(last.0, middle) < 1e-4);
        assert!((first.2.y - 6.).abs() < 1e-4 && (last.1.y - 6.).abs() < 1e-4);
        assert_eq!((first.0, last.3), (p, q));
    }

    #[test]
    fn closing_corners_compete_for_the_same_edge() {
        let points = [
            P::new(0., 0.),
            P::new(10., 0.),
            P::new(10., 4.),
            P::new(0., 4.),
        ];
        let err = rounded(&points, true, &[2., 0., 0., 3.]).unwrap_err();
        assert_eq!((err.from, err.to), (points[3], points[0]));
        assert_eq!((err.head, err.tail, err.len, err.need), (3., 2., 4., 5.));
        let (start, segs) = rounded(&points, false, &[9., 2., 2., 9.]).unwrap();
        assert_eq!(start, points[0]);
        assert_eq!(segs.last(), Some(&IrSeg::Line(points[3])));
        assert_eq!(
            segs.iter()
                .filter(|s| matches!(s, IrSeg::Curve { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn wave_easing_reserves_straight_segments_at_both_ends() {
        let a = P::new(0., 0.);
        let b = P::new(40., 0.);
        let mut pts = wave(a, b, 2., 8.).unwrap();
        assert!(pts.iter().any(|p| (p.y - 2.).abs() < 1e-6));
        ease_wave_ends(&mut pts, 8., 3., 5.);
        assert_eq!(&pts[..2], &[a, P::new(3., 0.)]);
        assert_eq!(&pts[pts.len() - 2..], &[P::new(35., 0.), b]);
        assert!(pts.windows(2).all(|w| w[0].x < w[1].x));
        ease_wave_ends(&mut pts, 8., 22., 18.);
        assert_eq!(pts, [a, b]);
        assert_eq!(wave(a, b, 2., 44.).unwrap(), [a, b]);
        assert!(matches!(wave(a, b, 1., 0.0001), Err(NoWave::TooFine)));
        assert!(matches!(
            wave(a, b, 1., 0.),
            Err(NoWave::NotAPositivePeriod)
        ));
        assert!(matches!(wave(a, b, f32::NAN, 1.), Err(NoWave::NonFinite)));
        let samples = snake(a, b, 8., 8., 2.);
        assert_eq!((samples[1], samples[5]), (P::new(8., 0.), P::new(10., 2.)));
        assert_eq!(samples.last(), Some(&b));
    }

    #[test]
    fn pgf_quarter_waves_and_parabolas_share_a_level_tangent_at_the_bend() {
        let a = P::new(0., 0.);
        let b = P::new(20., 0.);
        let peak = P::new(10., 8.);
        let IrSeg::Curve { c2, .. } = sine(a, peak) else {
            panic!()
        };
        let IrSeg::Curve { c1, .. } = cosine(peak, b) else {
            panic!()
        };
        assert_eq!((c2.y, c1.y), (peak.y, peak.y));
        let (_, parts) = parabola(a, b, peak);
        let [IrSeg::Curve { c2, to, .. }, IrSeg::Curve { c1, .. }] = parts.as_slice()
        else {
            panic!()
        };
        assert_eq!((*to, c2.y, c1.y), (peak, peak.y, peak.y));
        assert_eq!(parabola(a, b, a).1.len(), 1);
        assert_eq!(parabola(a, a, a).1, [IrSeg::Line(a)]);
    }

    #[test]
    fn the_brace_cusp_follows_the_chord_and_mirrors_without_moving_along_it() {
        let a = P::new(2., 3.);
        let b = P::new(2., 23.);
        for (mirror, x) in [(false, -2.), (true, 6.)] {
            let (_, parts) = brace(a, b, 4., 0.25, mirror);
            assert_eq!(parts.len(), 6);
            assert!(matches!(parts[2],IrSeg::Curve{to,..} if to==P::new(x,8.)));
            assert!(matches!(parts[5],IrSeg::Curve{to,..} if to==b));
        }
        assert_eq!(brace(a, b, 0., 0.5, false).1, [IrSeg::Line(b)]);
    }

    #[test]
    fn tangent_cuts_can_cross_segments_but_bending_stops_at_the_first_joint() {
        let line = Seg::Line {
            a: P::new(0., 0.),
            b: P::new(3., 0.),
        };
        let arc = Seg::Arc {
            center: P::new(3., 2.),
            r: 2.,
            from: -90.,
            sweep: 90.,
        };
        let path = Path {
            segs: vec![line, arc],
            closed: false,
        };
        let total = length(&path);
        let curve = seg_length(&arc);
        assert!((curve - std::f32::consts::PI).abs() < 1e-4);
        assert_eq!(arrow_cut_limits(&path, false, false, false), (3., curve));
        assert_eq!(arrow_cut_limits(&path, true, false, false), (total, curve));
        assert_eq!(arrow_cut_limits(&path, false, true, false), (3., total));
        assert_eq!(arrow_cut_limits(&path, false, false, true), (total, total));
        assert_eq!(curvature(&path, false), 0.);
        assert!((curvature(&path, true) - 0.5).abs() < 1e-5);
        assert!(slice(&path, 2., 2.).is_none());
        assert!(slice(&path, f32::NAN, total).is_none());
    }

    #[test]
    fn resolving_compound_paths_closes_each_run_without_measuring_the_jump() {
        use crate::ir::{Style, Subpath};
        let style = Style::default();
        let (a, b, c) = (P::new(1., 1.), P::new(4., 1.), P::new(4., 5.));
        let (p, q) = (P::new(91., 3.), P::new(96., 3.));
        let triangle = resolve(&Item::Line {
            pts: vec![a, b, c],
            closed: true,
            style: style.clone(),
        })
        .unwrap();
        let curve = resolve(&Item::Curve {
            p0: p,
            c1: p,
            c2: q,
            p3: q,
            style: style.clone(),
        })
        .unwrap();
        let run = Subpath::new(a, vec![IrSeg::Line(b), IrSeg::Line(c)], true);
        let path = |subpaths| {
            resolve(&Item::Path {
                subpaths,
                style: style.clone(),
            })
            .unwrap()
        };
        let single = path(vec![run.clone()]);
        assert!(single.closed);
        assert_eq!(single.segs, triangle.segs);
        assert_eq!(length(&single), 12.);
        let both = path(vec![
            run,
            Subpath::new(
                p,
                vec![IrSeg::Curve {
                    c1: p,
                    c2: q,
                    to: q,
                }],
                false,
            ),
        ]);
        assert!(!both.closed);
        assert_eq!(both.segs[2], Seg::Line { a: c, b: a });
        assert_eq!(both.segs[3..], curve.segs);
        assert_eq!(length(&both), 17.);
        assert_eq!(at_distance(&both, 12.).unwrap().p, a);
        assert_eq!(at(&both, 1.).unwrap().p, q);
        assert!(path(vec![]).segs.is_empty());
        assert!(
            resolve(&Item::Point {
                pos: a,
                name: String::new(),
                dot: true,
                style
            })
            .is_none()
        );
    }

    #[test]
    fn resolving_clockwise_arcs_keeps_the_inner_wedge_edge_counterclockwise() {
        let center = P::new(1., 2.);
        let arc = resolve(&Item::Arc {
            center,
            r: 6.,
            from: 90.,
            to: 0.,
            style: Default::default(),
        })
        .unwrap();
        let wedge = resolve(&Item::Wedge {
            center,
            outer: 6.,
            inner: 2.,
            from: 90.,
            to: 0.,
            style: Default::default(),
        })
        .unwrap();
        assert!(!arc.closed && wedge.closed);
        assert_eq!(wedge.segs[0], arc.segs[0]);
        assert_eq!(
            wedge.segs[1],
            Seg::Line {
                a: P::new(7., 2.),
                b: P::new(3., 2.)
            }
        );
        assert_eq!(eval(&wedge.segs[2], 0.).1, (0., 1.));
        assert!((length(&wedge) - (4. * std::f32::consts::PI + 8.)).abs() < 1e-5);
        assert!(
            dist(
                at_distance(&wedge, length(&wedge) - 2.).unwrap().p,
                P::new(1., 6.)
            ) < 1e-5
        );
    }

    #[test]
    fn resolving_rectangles_limits_rounding_to_the_shorter_half_side() {
        let rect = |radius| {
            resolve(&Item::Rect {
                min: P::new(-2., 1.),
                max: P::new(8., 5.),
                radius,
                style: Default::default(),
            })
            .unwrap()
        };
        let square = rect(0.);
        assert_eq!(length(&square), 28.);
        assert_eq!(at_distance(&square, 26.).unwrap().p, P::new(-2., 3.));
        let capsule = rect(20.);
        assert_eq!(capsule.segs, rect(2.).segs);
        assert!((length(&capsule) - (12. + 4. * std::f32::consts::PI)).abs() < 1e-5);
        for (shape, count) in [(square, 3), (capsule, 7)] {
            assert!(shape.closed);
            assert_eq!(shape.segs.len(), count);
            for pair in shape.segs.windows(2) {
                assert!(dist(eval(&pair[0], 1.).0, eval(&pair[1], 0.).0) < 1e-5);
            }
        }
    }

    #[test]
    fn resolving_a_circle_and_an_ellipse_visits_the_four_poles_in_order() {
        let center = P::new(2., -3.);
        for (item, ry) in [
            (
                Item::Circle {
                    center,
                    r: 8.,
                    style: Default::default(),
                },
                8.,
            ),
            (
                Item::Ellipse {
                    center,
                    rx: 8.,
                    ry: 3.,
                    style: Default::default(),
                },
                3.,
            ),
        ] {
            let path = resolve(&item).unwrap();
            assert!(path.closed);
            for (i, (x, y)) in [(8., 0.), (0., ry), (-8., 0.), (0., -ry), (8., 0.)]
                .into_iter()
                .enumerate()
            {
                let hit = at(&path, i as f32 / 4.).unwrap();
                assert!(dist(hit.p, center.shifted(x, y)) < 1e-4);
                assert!((x * hit.tangent.0 + y * hit.tangent.1).abs() < 1e-4);
                assert!(x * hit.tangent.1 - y * hit.tangent.0 > 0.);
            }
        }
    }

    #[test]
    fn collapsed_handles_take_the_limiting_tangent_at_either_end() {
        let a = P::new(91., 3.);
        let b = P::new(1091., 3.);
        for (c, dir) in [(a, (1., 0.)), (a.shifted(0., 1.), (0., 1.)), (b, (1., 0.))] {
            let forward = Seg::Cubic {
                p0: a,
                c1: a,
                c2: c,
                p3: b,
            };
            let backward = Seg::Cubic {
                p0: b,
                c1: c,
                c2: a,
                p3: a,
            };
            assert_eq!(eval(&forward, 0.).1, dir);
            assert_eq!(eval(&backward, 1.).1, (-dir.0, -dir.1));
        }
    }

    #[test]
    fn slicing_cubics_preserves_the_parameterization_between_both_cuts() {
        let (p0, c1, c2, p3) = (
            P::new(-3., 4.),
            P::new(10., 8.),
            P::new(3., -7.),
            P::new(4., 1.),
        );
        let whole = Seg::Cubic { p0, c1, c2, p3 };
        for (start, end) in [(0., 0.6), (0.2, 0.8), (0.4, 1.)] {
            let part = cubic_part(p0, c1, c2, p3, start, end).unwrap();
            for t in [0., 0.25, 0.5, 1.] {
                let (point, (x, y)) = eval(&part, t);
                let (expected, (dx, dy)) = eval(&whole, start + t * (end - start));
                assert!(dist(point, expected) < 1e-5);
                assert!((x - dx).hypot(y - dy) < 1e-5);
            }
        }
        for (a, b) in [(0.5, 0.5), (-0.2, 0.), (0.7, 1.1)] {
            assert!(cubic_part(p0, c1, c2, p3, a, b).is_none());
        }
        let path = Path {
            segs: vec![whole],
            closed: false,
        };
        let piece = slice(&path, length(&path) * 0.25, length(&path) * 0.75).unwrap();
        assert!((length(&piece) / length(&path) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn slicing_a_closed_arc_can_keep_a_straight_tail_of_the_diameter() {
        let center = P::new(1., 1.);
        let arc = Seg::Arc {
            center,
            r: 4.,
            from: 0.,
            sweep: -180.,
        };
        let path = Path {
            segs: vec![arc],
            closed: true,
        };
        let half = seg_length(&arc);
        let part = slice(&path, half / 2., half + 3.).unwrap();
        assert!(!part.closed);
        assert_eq!(
            part.segs[0],
            Seg::Arc {
                center,
                r: 4.,
                from: -90.,
                sweep: -90.
            }
        );
        assert!(dist(at(&part, 1.).unwrap().p, P::new(0., 1.)) < 1e-5);
        let full = slice(&path, -2., half + 40.).unwrap();
        assert!(full.closed);
        assert_eq!(full.segs, path.segs);
        assert!(slice_seg(&arc, 1., 2.).is_none());
        assert!(slice(&path, half, half / 2.).is_none());
        assert!(slice(&path, 0., f32::INFINITY).is_none());
    }

    fn vertical_run() -> Path {
        Path {
            segs: vec![Seg::Line {
                a: P::new(2., 0.),
                b: P::new(2., 32.),
            }],
            closed: false,
        }
    }

    fn motif(kind: PatternKind) -> Pattern {
        Pattern {
            kind,
            amplitudes: vec![3., 6.],
            pitch: Pitch::Count(1),
            start: 0.,
            stop: 1.,
            connect: false,
        }
    }

    #[test]
    fn decorated_vertical_paths_take_positive_offsets_to_the_left() {
        use PatternKind::*;
        let run = vertical_run();
        for (kind, peak, trough) in [(Wave, 4, 12), (Zigzag, 1, 3), (Square, 1, 3)] {
            let p = Pattern {
                start: 0.25,
                stop: 0.9,
                pitch: Pitch::Length(16.),
                connect: true,
                ..motif(kind)
            };
            let Item::Line { pts, closed, .. } =
                p.sample(&run, Default::default()).unwrap()
            else {
                panic!()
            };
            assert!(!closed);
            assert_eq!(pts[..2], [P::new(2., 0.), P::new(2., 8.)]);
            assert_eq!(pts[1 + peak].x, -1.);
            assert_eq!(pts[1 + trough].x, 8.);
            assert_eq!(pts[pts.len() - 2..], [P::new(2., 24.), P::new(2., 32.)]);
        }
        let teeth = zigzag(&run, 12., 3.).unwrap();
        assert_eq!(teeth[1..3], [P::new(-1., 3.), P::new(5., 9.)]);
        assert_eq!(teeth[6..], [P::new(2., 30.), P::new(2., 32.)]);
        assert!(zigzag(&run, f32::from_bits(1), 2.).is_none());
        assert!(zigzag(&run, 12., f32::NAN).is_none());
    }

    #[test]
    fn closed_motifs_cross_the_seam_without_a_spoke() {
        let mut run = vertical_run();
        run.closed = true;
        let Item::Line { pts, closed, .. } = motif(PatternKind::Square)
            .sample(&run, Default::default())
            .unwrap()
        else {
            panic!()
        };
        assert!(closed);
        assert_eq!(
            pts,
            [
                P::new(-1., 0.),
                P::new(-1., 32.),
                P::new(8., 32.),
                P::new(8., 0.)
            ]
        );
        let mut p = motif(PatternKind::Coil);
        assert!(p.sample(&run, Default::default()).is_err());
        p.pitch = Pitch::Count(2);
        let Item::Path { subpaths, .. } = p.sample(&run, Default::default()).unwrap()
        else {
            panic!()
        };
        let sub = &subpaths[0];
        assert!(sub.closed);
        assert_eq!(sub.start, P::new(2., -8.));
        assert_eq!(sub.segs.len(), 4);
        assert!(matches!(sub.segs[3],IrSeg::Curve{to,..} if to==sub.start));
    }

    #[test]
    fn coil_control_points_give_the_requested_midpoint_height_between_leads() {
        let p = Pattern {
            start: 0.25,
            stop: 0.75,
            connect: true,
            ..motif(PatternKind::Coil)
        };
        let item = p.sample(&vertical_run(), Default::default()).unwrap();
        let path = resolve(&item).unwrap();
        let [Seg::Line { a, .. }, arch, Seg::Line { b, .. }] = path.segs.as_slice()
        else {
            panic!()
        };
        assert_eq!((*a, *b), (P::new(2., 0.), P::new(2., 32.)));
        assert_eq!(eval(arch, 0.5).0, P::new(-1., 16.));
        assert!(coil_arch(*a, *a, 1.).is_err());
        assert!(coil_arch(*a, *b, f32::MAX).is_err());
    }

    #[test]
    fn wave_sampling_rejects_excessive_counts_and_invalid_pitches() {
        let run = vertical_run();
        let mut p = motif(PatternKind::Wave);
        let check = |p: &Pattern| p.sample(&run, Default::default()).unwrap_err();
        for (pitch, message) in [
            (Pitch::Count(6251), "100,000"),
            (Pitch::Count(0), "cycle"),
            (Pitch::Length(33.), "no complete"),
            (Pitch::Length(-1.), "pitch"),
        ] {
            p.pitch = pitch;
            assert!(check(&p).contains(message));
        }
        p.pitch = Pitch::Count(1);
        p.amplitudes = vec![f32::NAN];
        assert!(check(&p).contains("finite"));
        p.amplitudes.clear();
        assert!(check(&p).contains("amplitude"));
        assert!(
            p.sample(
                &Path {
                    segs: vec![],
                    closed: false
                },
                Default::default()
            )
            .unwrap_err()
            .contains("length")
        );
    }

    #[test]
    fn trimming_distinguishes_a_retraced_curve_from_a_single_point() {
        let p = P::new(1., 0.);
        let q = P::new(9., 0.);
        assert_eq!(sub_cubic(p, p, p, p, 1., false), (p, p, p, p));
        assert_eq!(sub_cubic(p, q, q, p, 0., true), (p, q, q, p));
        // The curve reaches x = 7 at t = 1/2 before doubling back.
        let half = sub_cubic(p, q, q, p, 6., true);
        assert_eq!(half, (p, P::new(5., 0.), P::new(7., 0.), P::new(7., 0.)));
    }

    #[test]
    fn quarter_circle_handles_are_tangent_in_both_directions() {
        let center = P::new(2., 5.);
        assert!(arc_cubics(center, 0., 0., 90.).is_empty());
        assert!(arc_cubics(center, 2., 0., 0.).is_empty());
        for sign in [-1., 1.] {
            let arc = arc_cubics(center, 2., 0., sign * 90.);
            let &[(p0, c1, c2, p3)] = arc.as_slice() else {
                panic!()
            };
            assert_eq!(p0, P::new(4., 5.));
            assert!(dist(c1, p0.shifted(0., sign * KAPPA * 2.)) < 1e-5);
            assert!(dist(c2, p3.shifted(KAPPA * 2., 0.)) < 1e-5);
            assert!(dist(p3, center.shifted(0., sign * 2.)) < 1e-5);
        }
    }
}
