//! Camera-space projection of points, polylines and convex faces.
use crate::P;

type Point = [f64; 3];

/// View angles in degrees and optional perspective distances.
#[derive(Default)]
pub struct Camera {
    /// Angles about `[x, y, z]` in degrees. See [`rotation`] for the order.
    pub view: Point,
    /// Use perspective projection. The default is orthographic.
    pub perspective: bool,
    /// Camera position on the positive z axis. Only valid in perspective mode.
    /// When omitted, it is chosen from the rotated scene bounds.
    pub distance: Option<f64>,
    /// Distance from the camera to its near clipping plane. In perspective
    /// mode this must be positive and smaller than the camera distance.
    pub near: Option<f64>,
    /// Discard closed faces whose projected signed area is zero or negative.
    pub cull: bool,
}

/// An open point sequence or a closed convex face.
pub struct Object {
    /// Vertices in order as `[x, y, z]` before applying the camera rotation.
    pub points: Vec<Point>,
    /// Treat the vertices as a convex face with an implicit closing edge.
    pub closed: bool,
    /// Splitting is safe only when a new closing edge will not be stroked.
    pub split: bool,
}

/// A visible fragment in drawing order.
pub struct Fragment {
    /// Index in the original sequence, shared by fragments of the same object.
    pub source: usize,
    /// Vertices after clipping and projection, in drawing coordinates.
    pub points: Vec<P>,
}

// Rx Ry Rz, as in CeTZ's ortho-matrix. The homogeneous row is constant.
/// Build a rotation from `[x, y, z]` angles in degrees. Each point rotates
/// about z first, then y, then x.
pub fn rotation(view: Point) -> impl Fn(Point) -> Point {
    let [(a, b), (c, d), (e, f)] = view.map(|v| v.to_radians().sin_cos());
    move |[x, y, z]| {
        let (x, y) = (f * x - e * y, e * x + f * y);
        let (x, z) = (d * x + c * z, d * z - c * x);
        [x, b * y - a * z, a * y + b * z]
    }
}

fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

// A convex face cuts the other plane in a single interval. Project both
// intervals onto their common direction before deciding to split.
fn split_pair(a: &[Point], b: &[Point], camera: Option<f64>) -> Option<[Vec<Point>; 2]> {
    let normal = |face: &[Point]| {
        // A repeated first vertex makes the first edge unusable as a normal basis.
        face[1..]
            .windows(2)
            .map(|pair| cross(delta(pair[0], face[0]), delta(pair[1], face[0])))
            .max_by(|x, y| dot(*x, *x).total_cmp(&dot(*y, *y)))
            .unwrap()
    };
    let na = normal(a);
    let nb = normal(b);
    let axis = cross(na, nb);
    // Points on the same plane can drift slightly after rotation.
    let scale = a
        .iter()
        .chain(b)
        .flatten()
        .fold(0_f64, |m, v| m.max(v.abs()));
    let eps = 64. * f64::EPSILON * scale;
    let side = camera.map_or(nb[2], |d| dot(nb, delta([0., 0., d], b[0])));
    if side == 0. {
        return None;
    }
    let side = side.signum();
    let distance = |n, v| {
        let height = dot(n, v);
        if height.abs() <= eps * dot(n, n).sqrt() {
            0.
        } else {
            height
        }
    };
    let da = |p| side * distance(nb, delta(p, b[0]));
    let db = |p| distance(na, delta(p, a[0]));
    fn interval(
        face: &[Point],
        dist: impl Fn(Point) -> f64,
        axis: Point,
    ) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        if !face.iter().any(|&p| dist(p) < 0.) || !face.iter().any(|&p| dist(p) > 0.) {
            return None;
        }
        for (&p, &q) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (x, y) = (dist(p), dist(q));
            if (x <= 0.) != (y <= 0.) {
                let t = dot(intersection(p, q, x, y), axis);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
        Some((lo, hi))
    }
    let (l, r) = interval(a, da, axis)?;
    let (u, v) = interval(b, db, axis)?;
    if r.min(v) - l.max(u) <= eps * dot(axis, axis).sqrt() {
        return None;
    }
    Some([
        clip(a.to_vec(), da, true).pop()?,
        clip(a.to_vec(), |p| -da(p), true).pop()?,
    ])
}

fn intersection(a: Point, b: Point, x: f64, y: f64) -> Point {
    if x == 0. {
        return a;
    }
    if y == 0. {
        return b;
    }
    let t = x / (x - y);
    std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

fn clip(points: Vec<Point>, dist: impl Fn(Point) -> f64, face: bool) -> Vec<Vec<Point>> {
    if points.iter().all(|&p| dist(p) <= 0.) {
        return vec![points];
    }
    let mut parts = vec![];
    let mut part = vec![];
    let mut prev = if face {
        *points.last().unwrap()
    } else {
        points[0]
    };
    for p in points {
        let (x, y) = (dist(prev), dist(p));
        if (y <= 0.) != (x <= 0.) {
            let hit = intersection(prev, p, x, y);
            if hit != prev && hit != p {
                part.push(hit)
            }
            if !face && y > 0. {
                if part.len() >= 2 {
                    parts.push(std::mem::take(&mut part))
                } else {
                    part.clear()
                }
            }
        }
        if y <= 0. {
            part.push(p)
        }
        prev = p;
    }
    if part.len() >= if face { 3 } else { 2 } {
        parts.push(part)
    }
    parts
}

impl Camera {
    /// Clip in camera space and return visible fragments from far to near.
    pub fn project(self, mut objects: Vec<Object>) -> Result<Vec<Fragment>, String> {
        let Self {
            view,
            perspective,
            distance,
            near,
            cull,
        } = self;
        if objects.is_empty() {
            return Err("A projection needs geometry".into());
        }
        if !perspective && (distance.is_some() || near.is_some()) {
            return Err("Camera distances require perspective".into());
        }
        if view.iter().any(|angle| !angle.is_finite()) {
            return Err("Expected finite view angles".into());
        }
        let rotate = rotation(view);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for object in &mut objects {
            let pts = &mut object.points;
            if pts.is_empty()
                || (object.closed && pts.len() < 3)
                || pts.iter().flatten().any(|v| !v.is_finite())
            {
                return Err("Invalid projection geometry".into());
            }
            for p in pts {
                *p = rotate(*p);
                if p.iter().any(|v| !v.is_finite()) {
                    return Err("Projection overflow".into());
                }
                lo = lo.min(p[2]);
                hi = hi.max(p[2]);
            }
        }
        let span = hi - lo;
        let near = near.unwrap_or(0.01 * span.max(1.));
        let d = distance.unwrap_or((hi + (3. * near).max(2. * span)).max(2. * near));
        if near >= d {
            return Err("Near plane must be closer than camera distance".into());
        }
        if [near, d].iter().any(|v| !v.is_finite() || *v <= 0.) {
            return Err("Expected positive finite camera distances".into());
        }
        let limit = if perspective { d - near } else { f64::INFINITY };
        let mut parts = vec![];
        for (source, object) in objects.into_iter().enumerate() {
            for points in clip(object.points, |p| p[2] - limit, object.closed) {
                parts.push((source, Object { points, ..object }));
            }
        }
        let mut ordered = false;
        if let [(source, a), (_, b)] = parts.as_mut_slice()
            && a.closed
            && a.split
            && b.closed
            && b.split
            && let Some([far, near_part]) =
                split_pair(&a.points, &b.points, perspective.then_some(d))
        {
            a.points = far;
            let front = (
                *source,
                Object {
                    points: near_part,
                    ..*a
                },
            );
            parts.push(front);
            ordered = true;
        }
        let mut out = vec![];
        for (
            source,
            Object {
                points: part,
                closed,
                ..
            },
        ) in parts
        {
            let depth = part.iter().map(|p| p[2]).sum::<f64>() / part.len() as f64;
            let mut xy = vec![];
            for [x, y, z] in part {
                let scale = if perspective {
                    d / (d - z).max(near)
                } else {
                    1.
                };
                let pair = [x * scale, y * scale];
                if !pair.iter().all(|n| (*n as f32).is_finite()) {
                    return Err("Projection overflow".into());
                }
                xy.push(pair)
            }
            if closed
                && cull
                && xy
                    .iter()
                    .zip(xy.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum::<f64>()
                    <= 0.
            {
                continue;
            }
            let points = xy
                .into_iter()
                .map(|[x, y]| P::new(x as f32, y as f32))
                .collect();
            out.push((depth, Fragment { source, points }));
        }
        if !ordered {
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        Ok(out.into_iter().map(|(_, fragment)| fragment).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_a_polyline_keeps_disjoint_runs_separate() {
        let a = [-1., 0., 0.];
        let b = [1., 2., 2.];
        let c = [-1., 4., 4.];
        let split = clip(vec![a, b, c], |p| p[0], false);
        assert_eq!(split, [vec![a, [0., 1., 1.]], vec![[0., 3., 3.], c]]);
        assert_eq!(
            clip(vec![a, b, c], |p| p[0], true),
            [vec![a, [0., 1., 1.], [0., 3., 3.], c]]
        );
    }

    #[test]
    fn a_vertex_on_the_clip_plane_is_not_inserted_twice() {
        let p = [0., 1., 2.];
        let q = [-3., 1., 2.];
        let outside = [2., 4., 5.];
        assert_eq!(
            clip(vec![outside, p, q, p, outside], |v| v[0], false),
            [vec![p, q, p]]
        );
        assert!(clip(vec![outside, p, outside], |v| v[0], false).is_empty());
    }

    #[test]
    fn splitting_a_face_does_not_depend_on_which_vertex_starts_the_ring() {
        let mut slope = [
            [-2., -1., -1.],
            [2., -1., 1.],
            [2., 1., 1.],
            [-2., 1., -1.],
            [-2., -1., -1.],
        ];
        let flat = [[-2., -1., 0.], [2., -1., 0.], [2., 1., 0.], [-2., 1., 0.]];
        for _ in 0..slope.len() {
            let [back, front] =
                split_pair(&slope, &flat, Some(4.)).expect("intersecting planes");
            assert!(back.iter().all(|p| p[2] <= 0.));
            assert!(front.iter().all(|p| p[2] >= 0.));
            for seam in [[0., -1., 0.], [0., 1., 0.]] {
                assert!(back.contains(&seam) && front.contains(&seam));
            }
            slope.rotate_left(1);
        }
    }

    fn object(points: &[Point], closed: bool) -> Object {
        Object {
            points: points.to_vec(),
            closed,
            split: closed,
        }
    }

    #[test]
    fn camera_rotates_about_z_then_y_then_x_before_projecting() {
        let camera = Camera {
            view: [90., 90., 90.],
            perspective: true,
            distance: Some(8.),
            near: Some(1.),
            ..Camera::default()
        };
        // The three turns take (x,y,z) to (z,-y,x). The first point then doubles.
        let parts = camera
            .project(vec![object(&[[4., 1., 3.], [0., 2., 5.]], false)])
            .unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].points, [P::new(6., -2.), P::new(5., -2.)]);
    }

    #[test]
    fn the_near_plane_cuts_edges_in_camera_space_before_division() {
        let camera = Camera {
            perspective: true,
            distance: Some(6.),
            near: Some(2.),
            cull: true,
            ..Camera::default()
        };
        let face = [[-3., 0., 2.], [3., 0., 2.], [0., 4., 6.]];
        let mut reversed = face;
        reversed.reverse();
        let parts = camera
            .project(vec![
                object(&reversed, true),
                object(&face, true),
                object(&[[2., 1., 5.]], false),
                object(&[[2., 1., -6.]], false),
            ])
            .unwrap();
        assert_eq!(parts.iter().map(|f| f.source).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(parts[0].points, [P::new(1., 0.5)]);
        assert_eq!(
            parts[1].points,
            [
                P::new(-4.5, 6.),
                P::new(-4.5, 0.),
                P::new(4.5, 0.),
                P::new(4.5, 6.),
            ]
        );
    }

    #[test]
    fn meeting_only_at_a_corner_or_on_an_extended_plane_creates_no_seam() {
        let flat = [[-2., -1., 0.], [2., -1., 0.], [2., 1., 0.], [-2., 1., 0.]];
        for y in [1., 2.] {
            let slope = [
                [-1., y, -1.],
                [1., y, 1.],
                [1., y + 2., 1.],
                [-1., y + 2., -1.],
            ];
            assert!(split_pair(&slope, &flat, None).is_none());
        }
        assert!(split_pair(&flat, &flat, None).is_none());
        let edge_on = [[0., -1., -1.], [0., 1., 0.], [0., -1., 1.]];
        assert!(split_pair(&flat, &edge_on, None).is_none());
    }

    #[test]
    fn projection_rejects_invalid_camera_parameters_and_coordinate_overflow() {
        let point = || object(&[[1., 2., 3.]], false);
        for (perspective, distance, near, reason) in [
            (false, 4., 1., "require perspective"),
            (true, 4., 4., "Near plane"),
            (true, 4., 0., "positive finite"),
            (true, f64::NAN, 1., "positive finite"),
        ] {
            let camera = Camera {
                perspective,
                distance: Some(distance),
                near: Some(near),
                ..Camera::default()
            };
            let error = camera.project(vec![point()]).err().unwrap();
            assert!(error.contains(reason), "{error}");
        }
        assert!(Camera::default().project(vec![]).is_err());
        assert!(
            Camera {
                view: [0., f64::NAN, 0.],
                ..Camera::default()
            }
            .project(vec![point()])
            .is_err()
        );
        for bad in [
            object(&[], false),
            object(&[[1.; 3]; 2], true),
            object(&[[0., f64::NAN, 1.]], false),
            object(&[[1e100, 0., 0.]], false),
        ] {
            assert!(Camera::default().project(vec![bad]).is_err());
        }
    }
}
