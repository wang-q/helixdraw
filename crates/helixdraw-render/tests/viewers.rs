//! Compare the same IR in independent SVG and PDF viewers and the native rasterizer.
#![cfg(feature = "png")]

use helixdraw_geometry::tips::shortening;
use helixdraw_render::{
    ir::{
        Anchor, Arrow, Bounds, Drawing, Item, P, Paint, Rgba, Style, Tip, TipFill,
        TipKind,
        font::{Cut, Face, Font},
    },
    pdf, png, svg,
};
use std::{fs, path::Path, process::Command};
use tiny_skia::Pixmap;

const RED: Rgba = Rgba::rgb(1., 0., 0.);
const BLUE: Rgba = Rgba::rgb(0., 0., 1.);
const WHITE: Rgba = Rgba::rgb(1., 1., 1.);

fn rect(x: f32, y: f32, w: f32, h: f32, fill: Paint) -> Item {
    Item::Rect {
        min: P::new(x, y),
        max: P::new(x + w, y + h),
        radius: 0.,
        style: Style {
            fill: Some(fill),
            ..Style::default()
        },
    }
}

fn scene() -> Vec<Item> {
    // A line with no shaft still carries two tips with their own ink.
    let mut style = Style {
        arrow: Arrow::Both,
        ..Style::default()
    };
    style.heads.nstart = 1;
    style.heads.start[0] = Tip {
        kind: TipKind::Bar,
        length: 0.,
        width: 28.,
        line: 8.,
        ink: Some(Rgba { a: 0.4, ..RED }),
        ..Tip::head(1.)
    };
    style.heads.nend = 1;
    style.heads.end[0] = Tip {
        length: 30.,
        width: 32.,
        fill: TipFill::Colour(Rgba { a: 0.6, ..BLUE }),
        ..Tip::head(1.)
    };
    // IR endpoints describe the shortened shaft. The tips reach x=120 and 215.
    let (start, end) = shortening(&style.heads, style.arrow, style.width);
    vec![
        rect(0., 0., 240., 160., Paint::Solid(WHITE)),
        rect(
            10.,
            10.,
            80.,
            80.,
            Paint::Shade {
                top: RED,
                bottom: BLUE,
                angle: 0.,
            },
        ),
        Item::Clip {
            region: Box::new(rect(110., 10., 80., 80., Paint::Solid(WHITE))),
            items: vec![
                rect(100., 0., 120., 100., Paint::Solid(RED)),
                rect(150., 0., 70., 100., Paint::Solid(Rgba { a: 0.5, ..BLUE })),
            ],
        },
        Item::Text {
            pos: P::new(20., 120.),
            anchor: Anchor::West,
            rotate: 0.,
            size: 24.,
            text: "Helix".into(),
            face: Face::Ui,
            cut: Cut::Plain,
            text_length: None,
            color: Rgba::rgb(0., 0., 0.),
        },
        Item::Opacity {
            opacity: 0.5,
            items: vec![
                Item::Line {
                    pts: vec![P::new(120. + start, 125.), P::new(215. - end, 125.)],
                    closed: false,
                    style,
                },
                Item::Circle {
                    center: P::new(148., 125.),
                    r: 8.,
                    style: Style {
                        fill: Some(Paint::Solid(Rgba::with_alpha(0., 1., 0., 0.8))),
                        stroke: Some(Rgba { a: 0.6, ..RED }),
                        width: 4.,
                        ..Style::default()
                    },
                },
            ],
            excluded: vec![],
        },
    ]
}

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(0., 0.),
            max: P::new(240., 160.),
        },
        font: Font::builtin(),
    }
}

fn check(name: &str, image: &Pixmap) -> [u32; 4] {
    assert_eq!((image.width(), image.height()), (240, 160), "{name}");
    // Sample away from antialiased edges, in top-down image coordinates.
    for (x, y, expected) in [
        (50, 80, [222, 0, 33]),
        (50, 140, [30, 0, 225]),
        (120, 100, [255, 0, 0]),
        (170, 100, [128, 0, 128]),
        (205, 100, [255, 255, 255]),
        (124, 35, [255, 204, 204]),
        (148, 35, [153, 255, 153]),
        (154, 35, [214, 178, 138]), // Stroke over fill inside one transparency group.
        (156, 35, [255, 178, 178]),
        (161, 35, [255, 255, 255]),
        (200, 35, [178, 178, 255]),
    ] {
        let p = image.pixel(x, y).unwrap();
        let rgb = [p.red(), p.green(), p.blue()];
        assert!(
            p.alpha() == 255
                && rgb.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 6),
            "{name} at ({x},{y}): got {p:?}, expected {expected:?}"
        );
    }
    let mut ink = [110, 60, 0, 0];
    for y in 0..60 {
        for x in 0..110 {
            if image.pixel(x, y).unwrap().red() < 192 {
                ink = [ink[0].min(x), ink[1].min(y), ink[2].max(x), ink[3].max(y)];
            }
        }
    }
    assert!(ink[0] < ink[2] && ink[1] < ink[3], "{name}: missing label");
    ink
}

#[test]
fn native_reference_has_the_expected_colors_and_label() -> Result<(), String> {
    let image = Pixmap::decode_png(&png::to_png(page(&scene()), 1)?).unwrap();
    check("PNG", &image);
    Ok(())
}

#[test]
#[ignore = "requires Firefox and Poppler, exercised by the Linux CI job"]
fn external_viewers_match_the_native_image() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("viewers-{}", std::process::id()));
    fs::create_dir(&root)?;
    eprintln!("Viewer outputs: {}", root.display());
    let items = scene();
    let drawing = page(&items);
    let native = png::to_png(drawing, 1)?;
    fs::write(root.join("native.png"), &native)?;
    let xml = svg::to_svg_with_options(drawing, svg::SvgOptions { outline_text: true })?;
    fs::write(root.join("page.svg"), xml)?;
    fs::write(root.join("page.pdf"), pdf::to_pdf(drawing)?)?;

    let profile = root.join("profile");
    fs::create_dir(&profile)?;
    let firefox = Command::new("firefox")
        .args(["--no-remote", "--profile"])
        .arg(&profile)
        .args(["--headless", "--window-size", "240,160", "--screenshot"])
        .arg(root.join("svg.png"))
        .arg(format!("file://{}", root.join("page.svg").display()))
        .status()?;
    assert!(firefox.success(), "Firefox exited with {firefox}");
    assert!(
        root.join("svg.png").is_file(),
        "Firefox did not write svg.png. Check access to {}",
        root.display()
    );
    let poppler = Command::new("pdftoppm")
        .current_dir(&root)
        .args(["-scale-to", "240", "-singlefile", "-png", "page.pdf", "pdf"])
        .status()?;
    assert!(poppler.success(), "pdftoppm exited with {poppler}");
    let text = Command::new("pdftotext")
        .arg(root.join("page.pdf"))
        .arg("-")
        .output()?;
    assert!(
        text.status.success(),
        "pdftotext exited with {}",
        text.status
    );
    assert_eq!(String::from_utf8(text.stdout)?.trim(), "Helix");

    let reference = check("PNG", &Pixmap::decode_png(&native)?);
    for name in ["svg.png", "pdf.png"] {
        let ink = check(name, &Pixmap::load_png(root.join(name))?);
        assert!(
            ink.iter().zip(reference).all(|(x, y)| x.abs_diff(y) <= 2),
            "{name}: label bounds {ink:?} differ from PNG {reference:?}"
        );
    }
    fs::remove_dir_all(root)?;
    Ok(())
}
