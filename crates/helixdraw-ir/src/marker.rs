use crate::{Item, P, Seg, Style, Subpath};

/// One command of a marker or arrow tip outline in its local frame.
///
/// The frame has its origin at the tip, the line running along `−x` behind it
/// and `+y` across to its left. The writer only places it; the shape is here.
#[derive(Clone, Copy, Debug)]
pub enum OutlineCommand {
    /// Start a new piece.
    Move(P),
    /// Straight on.
    Line(P),
    /// Cubic Bézier.
    Curve(P, P, P),
    /// Back to where the piece started.
    Close,
}

/// One local outline and frame shared by all centers in a scatter run.
#[derive(Clone, Debug)]
pub struct MarkerOutline {
    /// Path commands relative to the local tip.
    pub cmds: Vec<OutlineCommand>,
    /// Stroke and fill shared by every copy of the path.
    pub style: Style,
    /// Half the length along the local horizontal axis.
    pub lx: f32,
    /// Anchor offset along that axis.
    pub ax: f32,
    /// Horizontal shear per unit of local height.
    pub slant: f32,
    /// Local horizontal direction in figure coordinates.
    pub ex: (f32, f32),
    /// Local vertical direction, including reflection.
    pub ey: (f32, f32),
}

impl MarkerOutline {
    /// Apply the local frame and place its anchor at `center`.
    pub fn at(&self, center: P) -> Item {
        let (ax, ex, ey) = (self.ax, self.ex, self.ey);
        let map = |p: P| {
            let (mut x, y) = (p.x, p.y);
            x += self.slant * y;
            P::new(
                center.x + (x - ax) * ex.0 + y * ey.0,
                center.y + (x - ax) * ex.1 + y * ey.1,
            )
        };
        let mut subpaths: Vec<Subpath> = Vec::new();
        let mut cur: Option<Subpath> = None;
        for &cmd in &self.cmds {
            match cmd {
                OutlineCommand::Move(p) => {
                    if let Some(done) = cur.take() {
                        subpaths.push(done);
                    }
                    cur = Some(Subpath::new(map(p), Vec::new(), false));
                }
                OutlineCommand::Line(p) => {
                    if let Some(path) = cur.as_mut() {
                        path.segs.push(Seg::Line(map(p)));
                    }
                }
                OutlineCommand::Curve(a, b, p) => {
                    if let Some(path) = cur.as_mut() {
                        path.segs.push(Seg::Curve {
                            c1: map(a),
                            c2: map(b),
                            to: map(p),
                        });
                    }
                }
                OutlineCommand::Close => {
                    if let Some(path) = cur.as_mut() {
                        path.closed = true;
                    }
                }
            }
        }
        if let Some(done) = cur {
            subpaths.push(done);
        }

        Item::Path {
            subpaths,
            style: self.style.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slant_precedes_rotation_and_each_subpath_closes_independently() {
        use OutlineCommand::*;
        let origin = P::new(1., 0.);
        let m = MarkerOutline {
            cmds: vec![
                Move(origin),
                Line(P::new(1., 2.)),
                Close,
                Move(P::new(2., 0.)),
                Curve(P::new(3., 0.), P::new(3., 2.), P::new(1., 2.)),
            ],
            style: Style {
                width: 3.,
                ..Style::default()
            },
            lx: 5.,
            ax: 1.,
            slant: 0.5,
            ex: (0., 1.),
            ey: (-1., 0.),
        };
        let Item::Path { subpaths, style } = m.at(P::new(10., 20.)) else {
            panic!("expected a path")
        };
        assert_eq!(style.width, 3.);
        assert_eq!(
            subpaths,
            [
                Subpath::new(P::new(10., 20.), vec![Seg::Line(P::new(8., 21.))], true),
                Subpath::new(
                    P::new(10., 21.),
                    vec![Seg::Curve {
                        c1: P::new(10., 22.),
                        c2: P::new(8., 23.),
                        to: P::new(8., 21.)
                    }],
                    false
                )
            ]
        );
    }
}
