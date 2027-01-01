//! Static terminal previews. Labels occupy whole cells above the geometry.
use crate::{
    ir::{Anchor, Drawing, Item, Paint, Rgba},
    palette,
    raster::Layer,
};
use std::fmt::Write;
use tiny_skia::{Pixmap, Transform};

#[derive(Clone, Copy, Debug)]
/// Size and encoding of a terminal preview. The default is an 80 × 24 grid
/// with Unicode lines and braille cells, without color escapes.
pub struct Options {
    /// Number of character cells per row. See [`dimensions`] for grid limits.
    pub cols: u16,
    /// Number of rows. Each cell samples four vertical dots.
    pub rows: u16,
    /// Use ASCII geometry and reject labels containing non-ASCII characters.
    pub ascii: bool,
    /// Emit ANSI true-color foreground escapes for visible cells.
    pub color: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            ascii: false,
            color: false,
        }
    }
}

fn check(items: &[Item], nested: bool) -> Result<(), String> {
    for (index, item) in items.iter().enumerate() {
        match item {
            Item::Text { .. } if !item.geometry_is_finite() => {
                return Err(format!(
                    "Non-finite terminal label geometry at item {index}"
                ));
            }
            Item::Text { color, size, .. } if nested && color.a != 0. && *size > 0. => {
                return Err("Terminal cannot place grouped or clipped labels".into());
            }
            Item::Math { .. } => return Err("Terminal cannot typeset formulas".into()),
            Item::Clip { items, .. } | Item::Opacity { items, .. } => {
                check(items, true)?
            }
            _ => {}
        }
    }
    Ok(())
}

type Ink = [u8; 3];
/// Braille bit for each row and column of a cell.
pub const DOTS: [[u8; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];

fn symbol(canvas: &Pixmap, x: u32, y: u32, ascii: bool) -> (char, Ink) {
    let mut mask = 0u8;
    let mut peak = 0;
    let mut ink = [0; 3];
    for (dy, bits) in DOTS.into_iter().enumerate() {
        for (dx, bit) in bits.into_iter().enumerate() {
            let pixel = canvas.pixel(x * 2 + dx as u32, y * 4 + dy as u32).unwrap();
            if pixel.alpha() > 0 {
                mask |= bit;
                if pixel.alpha() > peak {
                    peak = pixel.alpha();
                    let p = pixel.demultiply();
                    ink = [p.red(), p.green(), p.blue()];
                }
            }
        }
    }
    let ch = if mask == 0 {
        ' '
    } else if ascii {
        match mask {
            255 => '#',
            71 | 184 => '|',
            9 | 18 | 36 | 192 => '-',
            _ => '*',
        }
    } else {
        char::from_u32(0x2800 + u32::from(mask)).unwrap()
    };
    (ch, ink)
}

// Direction bits: left, right, up, down. Keep mixed figures on the
// raster path so decoration and paint order are preserved.
fn wires(fig: Drawing<'_>, opt: &Options, t: Transform) -> Option<Vec<(u8, Ink)>> {
    let cols = usize::from(opt.cols);
    let rows = usize::from(opt.rows);
    let mut grid = None;
    for item in fig.items {
        if matches!(item, Item::Text { .. }) {
            continue;
        }
        let Item::Line {
            pts,
            closed: false,
            style,
        } = item
        else {
            return None;
        };
        let color = style.stroke?;
        if color.a != 1.
            || style.fill.is_some()
            || style.dash.is_some()
            || style.fading.is_some()
            || style.double.is_some()
            || !matches!(style.arrow, crate::ir::Arrow::No)
            || style.width <= 0.
            || !item.geometry_is_finite()
            || pts.len() < 2
        {
            return None;
        }
        let ink = [color.r, color.g, color.b].map(|v| (v * 255.).round() as u8);
        let cell = |p: crate::ir::P| {
            let x = (p.x * t.sx + t.tx) / 2.;
            let y = (p.y * t.sy + t.ty) / 4.;
            ((x as usize).min(cols - 1), (y as usize).min(rows - 1))
        };
        let cells = grid.get_or_insert_with(|| vec![(0u8, [0u8; 3]); cols * rows]);
        for pair in pts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if [a, b].iter().any(|p| {
                p.x < fig.bounds.min.x
                    || p.x > fig.bounds.max.x
                    || p.y < fig.bounds.min.y
                    || p.y > fig.bounds.max.y
            }) || (a.x != b.x && a.y != b.y)
            {
                return None;
            }
            let (x, y) = cell(a);
            let (u, v) = cell(b);
            let (lo, hi, step, back, next) = if a.y == b.y {
                (y * cols + x.min(u), y * cols + x.max(u), 1, 1, 2)
            } else {
                (y.min(v) * cols + x, y.max(v) * cols + x, cols, 4, 8)
            };
            for i in (lo..=hi).step_by(step) {
                let (bits, rgb) = &mut cells[i];
                if i > lo || lo == hi {
                    *bits |= back;
                }
                if i < hi || lo == hi {
                    *bits |= next;
                }
                *rgb = ink;
            }
        }
    }
    grid
}

fn junction(bits: u8, ascii: bool) -> char {
    if ascii {
        return match bits {
            0 => ' ',
            1..=3 => '-',
            4 | 8 | 12 => '|',
            _ => '+',
        };
    }
    [
        ' ', '─', '─', '─', '│', '┘', '└', '┴', '│', '┐', '┌', '┬', '│', '┤', '├', '┼',
    ][bits as usize]
}

/// Validate the cell count and return the grid size.
pub fn dimensions(opt: &Options) -> Result<(usize, usize), String> {
    let (cols, rows) = (usize::from(opt.cols), usize::from(opt.rows));
    if cols == 0 || rows == 0 || cols * rows > 1024 * 1024 {
        return Err("Expected 1 to 1048576 terminal cells".into());
    }
    Ok((cols, rows))
}

// A wide glyph occupies several cells, but only the first emits text.
fn write_label<'a>(
    cells: &mut [Option<(&'a str, Ink)>],
    text: &'a str,
    ink: Ink,
    index: usize,
) -> Result<(), String> {
    for (i, cell) in cells.iter_mut().enumerate() {
        if cell
            .replace((if i == 0 { text } else { "" }, ink))
            .is_some()
        {
            return Err(format!(
                "Terminal label collision at item {index}, increase grid size"
            ));
        }
    }
    Ok(())
}

/// Fit the figure into a fixed grid of 2 by 4 dot cells.
pub fn render(fig: Drawing<'_>, opt: &Options) -> Result<String, String> {
    let (cols, rows) = dimensions(opt)?;
    let (w, h) = fig.size();
    if !fig.bounds.is_finite() || w <= 0. || h <= 0. {
        return Err("Invalid terminal bounds".into());
    }
    let (width, height) = (cols as u32 * 2, rows as u32 * 4);
    let scale = (width as f32 / w).min(height as f32 / h);
    let dx = (width as f32 - w * scale) * 0.5 - fig.bounds.min.x * scale;
    let dy = (height as f32 - h * scale) * 0.5 + fig.bounds.max.y * scale;
    let t = Transform::from_row(scale, 0., 0., -scale, dx, dy);
    let mut canvas = Pixmap::new(width, height).ok_or("Invalid terminal canvas")?;
    let mut labels = vec![None; cols * rows];
    check(fig.items, false)?;
    // An opaque screen or paper background would set every terminal dot.
    let mut start = usize::from(matches!(
        fig.items.first(),
        Some(Item::Rect { min, max, radius: 0., style })
            if fig.items.len() > 1 && *min == fig.bounds.min && *max == fig.bounds.max
                && style.stroke.is_none() && style.fading.is_none()
                && (style.fill == palette::get("bg").map(Paint::Solid)
                    || style.fill == Some(Paint::Solid(Rgba::rgb(1.,1.,1.))))
    ));
    let wires = wires(
        Drawing {
            items: &fig.items[start..],
            ..fig
        },
        opt,
        t,
    );
    for (index, item) in fig.items.iter().enumerate() {
        let Item::Text {
            pos,
            anchor,
            text,
            rotate,
            color,
            size,
            ..
        } = item
        else {
            continue;
        };
        if wires.is_none() {
            Layer::Items(&fig.items[start..index]).draw(&mut canvas, t, fig.font)?;
        }
        start = index + 1;
        if color.a == 0. || *size <= 0. {
            continue;
        }
        let turn = rotate.rem_euclid(360.);
        if !matches!(turn, 0. | 90. | 270.)
            || (opt.ascii && !text.is_ascii())
            || text.chars().any(char::is_control)
        {
            return Err(format!(
                "Terminal item {index} requires horizontal or vertical printable text in the selected character set"
            ));
        }
        if text.is_empty() {
            continue;
        }
        let ink = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
        let len = unicode_width::UnicodeWidthStr::width(text.as_str());
        if turn != 0. {
            // The IR has already applied the anchor. Center a column of
            // upright characters on the rotated box in reading order.
            let invalid = || format!("Invalid vertical terminal label at item {index}");
            let b = crate::bounds::bounds_of(std::slice::from_ref(item), fig.font)
                .ok_or_else(invalid)?;
            let x = ((b.min.x * 0.5 + b.max.x * 0.5) * scale + dx) / 2.;
            let y = (dy - (b.min.y * 0.5 + b.max.y * 0.5) * scale) / 4.;
            let height = text.chars().count();
            if height > rows || !x.is_finite() || !y.is_finite() {
                return Err(invalid());
            }
            let top = ((y - height as f32 * 0.5).round() as usize).min(rows - height);
            let mut total = 0;
            for (i, (at, ch)) in text.char_indices().enumerate() {
                let width =
                    unicode_width::UnicodeWidthChar::width(ch).ok_or_else(invalid)?;
                if width == 0 || width > cols {
                    return Err(invalid());
                }
                total += width;
                let col = ((x - width as f32 * 0.5).round() as usize).min(cols - width);
                let row = top + if turn == 90. { height - 1 - i } else { i };
                let start = row * cols + col;
                write_label(
                    &mut labels[start..start + width],
                    &text[at..at + ch.len_utf8()],
                    ink,
                    index,
                )?;
            }
            if total != len {
                return Err(invalid());
            }
            continue;
        }
        let x = (pos.x * scale + dx) / 2.;
        let y = (dy - (pos.y + size * 0.3) * scale) / 4.;
        if len == 0 || len > cols || !x.is_finite() || !y.is_finite() {
            return Err(format!("Invalid terminal label at item {index}"));
        }
        let offset = match anchor {
            Anchor::West => 0.,
            Anchor::Center => 0.5,
            Anchor::East => 1.,
        };
        let col = ((x - len as f32 * offset).round() as usize).min(cols - len);
        let row = (y as usize).min(rows - 1);
        let start = row * cols + col;
        write_label(&mut labels[start..start + len], text, ink, index)?;
    }
    if wires.is_none() {
        Layer::Items(&fig.items[start..]).draw(&mut canvas, t, fig.font)?;
    }
    let mut out = String::new();
    for row in 0..rows {
        let mut active = None;
        for col in 0..cols {
            let mut buf = [0; 4];
            let (ch, ink) = if let Some(label) = labels[row * cols + col] {
                label
            } else {
                let (c, ink) = if let Some(grid) = &wires {
                    let (bits, ink) = grid[row * cols + col];
                    (junction(bits, opt.ascii), ink)
                } else {
                    symbol(&canvas, col as u32, row as u32, opt.ascii)
                };
                (&*c.encode_utf8(&mut buf), ink)
            };
            if opt.color && !ch.is_empty() && ch != " " && active != Some(ink) {
                let [r, g, b] = ink;
                write!(out, "\x1b[38;2;{r};{g};{b}m").unwrap();
                active = Some(ink);
            }
            out.push_str(ch);
        }
        if active.is_some() {
            out.push_str("\x1b[0m");
        }
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_dot_positions_have_distinct_braille_bits() {
        let mut pix = Pixmap::new(2, 4).unwrap();
        for (i, bit) in [1, 8, 2, 16, 4, 32, 64, 128].into_iter().enumerate() {
            pix.fill(tiny_skia::Color::TRANSPARENT);
            pix.data_mut()[i * 4..i * 4 + 4].copy_from_slice(&[0, 64, 0, 64]);
            let (c, ink) = symbol(&pix, 0, 0, false);
            assert_eq!(u32::from(c), 0x2800 + bit);
            assert_eq!(ink, [0, 255, 0]);
            assert_eq!(symbol(&pix, 0, 0, true).0, '*');
        }
    }

    #[test]
    fn ascii_shapes_and_ink_follow_coverage_and_the_most_opaque_sample() {
        for (indices, expected) in [
            (&[0, 2, 4, 6][..], '|'),
            (&[0, 1], '-'),
            (&[0, 1, 2, 3, 4, 5, 6, 7], '#'),
        ] {
            let mut pix = Pixmap::new(2, 4).unwrap();
            for &i in indices {
                pix.data_mut()[i * 4..i * 4 + 4].copy_from_slice(&[100, 0, 0, 100]);
            }
            pix.data_mut()[..4].copy_from_slice(&[0, 0, 255, 255]);
            assert_eq!(symbol(&pix, 0, 0, true), (expected, [0, 0, 255]));
        }
    }

    #[test]
    fn line_junctions_keep_orientation_and_fall_back_to_ascii() {
        for (bits, unicode, ascii) in [
            (0, ' ', ' '),
            (1, '─', '-'),
            (4, '│', '|'),
            (6, '└', '+'),
            (9, '┐', '+'),
            (14, '├', '+'),
            (15, '┼', '+'),
        ] {
            assert_eq!(junction(bits, false), unicode);
            assert_eq!(junction(bits, true), ascii);
        }
    }

    #[test]
    fn the_cell_limit_is_inclusive() {
        let mut opt = Options {
            cols: 1024,
            rows: 1024,
            ..Options::default()
        };
        assert_eq!(dimensions(&opt), Ok((1024, 1024)));
        opt.cols = 1025;
        assert!(dimensions(&opt).is_err());
        opt.cols = 0;
        assert!(dimensions(&opt).is_err());
    }

    use crate::ir::{
        Bounds, P, Style,
        font::{Cut, Face, Font},
    };

    fn label(text: &str, rotate: f32) -> Item {
        Item::Text {
            pos: P::new(4., 6.),
            anchor: Anchor::Center,
            text: text.into(),
            size: 1.,
            color: Rgba::rgb(0., 0., 1.),
            rotate,
            text_length: None,
            face: Face::Mono,
            cut: Cut::Plain,
        }
    }

    #[test]
    fn nested_labels_are_checked_even_when_suppressed() {
        let mut hidden = label("X", 0.);
        let Item::Text { color, .. } = &mut hidden else {
            unreachable!()
        };
        color.a = 0.;
        let group = |item| Item::Opacity {
            opacity: 0.5,
            items: vec![item],
            excluded: vec![],
        };
        check(&[group(hidden.clone())], false).unwrap();
        assert!(
            check(&[group(label("X", 0.))], false)
                .unwrap_err()
                .contains("grouped")
        );
        let Item::Text { rotate, .. } = &mut hidden else {
            unreachable!()
        };
        *rotate = f32::NAN;
        assert!(
            check(&[group(hidden)], false)
                .unwrap_err()
                .contains("Non-finite")
        );
    }

    fn grid(items: &[Item]) -> Drawing<'_> {
        Drawing {
            items,
            bounds: Bounds {
                min: P::new(0., 0.),
                max: P::new(8., 12.),
            },
            font: Font::builtin(),
        }
    }

    const CELLS: Options = Options {
        rows: 3,
        cols: 4,
        ascii: false,
        color: true,
    };

    #[test]
    fn reversed_runs_union_their_connections_but_last_ink_wins() {
        let wire = |pts, color| Item::Line {
            pts,
            closed: false,
            style: Style {
                stroke: Some(color),
                ..Style::default()
            },
        };
        let items = [
            wire(vec![P::new(8., 6.), P::new(0., 6.)], Rgba::rgb(1., 0., 0.)),
            wire(
                vec![P::new(2., 0.), P::new(2., 12.), P::new(8., 12.)],
                Rgba::rgb(0., 0., 1.),
            ),
        ];
        let t = Transform::from_row(1., 0., 0., -1., 0., 12.);
        let cells = wires(grid(&items), &CELLS, t).unwrap();
        let rows = cells
            .iter()
            .map(|(bits, _)| junction(*bits, false))
            .collect::<String>();
        assert_eq!(rows, " ┌───┼── │  ");
        assert_eq!(cells[5].1, [0, 0, 255]);
        assert_eq!(cells[6].1, [255, 0, 0]);
        let out = render(grid(&items), &CELLS).unwrap();
        assert_eq!(
            out.lines().nth(1),
            Some("\x1b[38;2;255;0;0m─\x1b[38;2;0;0;255m┼\x1b[38;2;255;0;0m──\x1b[0m")
        );
    }

    #[test]
    fn crossing_the_viewport_or_adding_a_diagonal_requires_raster_clipping() {
        for end in [P::new(11., 6.), P::new(7., 10.)] {
            let items = [Item::Line {
                pts: vec![P::new(0., 6.), end],
                closed: false,
                style: Style {
                    stroke: Some(Rgba::rgb(1., 0., 0.)),
                    ..Style::default()
                },
            }];
            assert!(wires(grid(&items), &CELLS, Transform::identity()).is_none());
            let out = render(grid(&items), &CELLS).unwrap();
            assert!(out.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)));
        }
    }

    #[test]
    fn vertical_wide_glyphs_block_horizontal_labels_in_both_cells() {
        let column = label("A中B", 450.);
        let out = render(
            grid(std::slice::from_ref(&column)),
            &Options {
                color: false,
                ..CELLS
            },
        )
        .unwrap();
        assert_eq!(out, "  B \n 中 \n  A \n");
        for x in [2., 4.] {
            let mut row = label("C", 0.);
            let Item::Text {
                ref mut pos,
                ref mut anchor,
                ..
            } = row
            else {
                unreachable!()
            };
            pos.x = x;
            *anchor = Anchor::West;
            let err = render(grid(&[column.clone(), row]), &CELLS).unwrap_err();
            assert!(err.contains("collision at item 1"));
        }
        for (text, rotate) in [
            ("ABCD", 90.),
            ("A\u{301}", 270.),
            ("x\ny", 0.),
            ("ab", -45.),
        ] {
            assert!(render(grid(&[label(text, rotate)]), &CELLS).is_err());
        }
    }
}
