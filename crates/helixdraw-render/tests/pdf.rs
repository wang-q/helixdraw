//! Inspect the exported page tree, font mappings and resources.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, Item, MathDraw, MathLayout, MathStyle, P, Rgba, Style,
        font::{Cut, Face, Font, math::FontId},
    },
    pdf::{self, PdfMetadata, PdfPage},
};

const BLUE: Rgba = Rgba::rgb(0., 0., 1.);

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(-4., -8.),
            max: P::new(64., 32.),
        },
        font: Font::builtin(),
    }
}

fn label(s: &str) -> Item {
    Item::Text {
        pos: P::new(10., 12.),
        text: s.into(),
        size: 12.,
        anchor: Anchor::West,
        face: Face::Ui,
        cut: Cut::Plain,
        color: BLUE,
        rotate: 15.,
        text_length: None,
    }
}

#[test]
fn tagged_pages_share_a_font_but_keep_their_original_indices() {
    let a = [label("Title")];
    let b = [label("Body")];
    let mut pages = [
        PdfPage::new(page(&a)),
        PdfPage::new(page(&b)),
        PdfPage::new(page(&b)),
    ];
    pages[0].alt = Some("Cover");
    pages[2].alt = Some("Details");
    let metadata = PdfMetadata {
        title: Some("Report"),
        author: Some("Editor"),
        subject: Some("Plots"),
    };
    let bytes = pdf::to_pdf_document(&pages, metadata).unwrap();
    let s = String::from_utf8_lossy(&bytes);
    for tag in [
        "/Count 3",
        "/Info ",
        "/Marked true",
        "/StructTreeRoot",
        "/S /Figure",
        "/K 0",
        "/Title (Report)",
        "/Author (Editor)",
        "/Subject (Plots)",
        "/S /Document",
        "/Alt (Cover)",
        "/Alt (Details)",
        "/StructParents 0",
        "/StructParents 2",
        "/ParentTree",
    ] {
        assert!(s.contains(tag), "{tag}");
    }
    assert_eq!(s.matches("/MediaBox").count(), 3);
    assert_eq!(s.matches("/ToUnicode").count(), 1);
    assert_eq!(s.matches("/FontFile2").count(), 1);
    assert_eq!(s.matches("/MCID 0").count(), 2);
    assert!(!s.contains("/StructParents 1"));
    pages[2].alt = Some(" ");
    assert!(
        pdf::to_pdf_document(&pages, metadata)
            .unwrap_err()
            .contains("alternative text")
    );
}

#[test]
fn unicode_aliases_get_one_cid_and_one_actual_text_override() {
    let formula = |ch: char| {
        let parts = MathLayout {
            width: 1.,
            height: 0.75,
            depth: 0.25,
            baseline: 0.75,
            axis: 0.25,
            items: vec![MathDraw::Glyph {
                x: 0.,
                y: 0.75,
                scale: 1.,
                font: FontId::MathItalic,
                char_code: ch as u32,
                color: BLUE,
            }],
        };
        Item::Math {
            pos: P::new(5., 10.),
            anchor: Anchor::West,
            latex: String::new(),
            size: 16.,
            color: BLUE,
            rotate: 0.,
            style: MathStyle::Inline,
            metrics: parts.metrics(16.),
            parts,
        }
    };
    let a = [formula('x')];
    let b = [formula('𝑥')];
    // The last page selects the ToUnicode entry. The other page needs ActualText.
    for (first, last, mapping, original) in [
        (&a, &b, "<0001> <D835DC65>", "/ActualText (x)"),
        (&b, &a, "<0001> <0078>", "/ActualText <FEFFD835DC65>"),
    ] {
        let pages = [page(last), page(first), page(last)];
        for sequence in [&pages[1..], &pages[..]] {
            let bytes = pdf::to_pdf_pages(sequence).unwrap();
            let out = String::from_utf8_lossy(&bytes);
            assert_eq!(out.matches("/ToUnicode").count(), 1);
            assert_eq!(out.matches("/ActualText").count(), 1);
            assert!(out.contains(&format!("1 beginbfchar\n{mapping}")));
            assert!(out.contains(original));
        }
    }
}

#[test]
fn empty_labels_need_no_font_and_unpainted_dots_need_no_path() {
    let dot = |visible| Item::Point {
        pos: P::new(1., 1.),
        name: "pt".into(),
        dot: visible,
        style: Style {
            stroke: Some(BLUE),
            ..Style::default()
        },
    };
    let items = [label(""), dot(false)];
    let bytes = pdf::to_pdf_with_metadata(page(&items), PdfMetadata::default()).unwrap();
    let s = String::from_utf8_lossy(&bytes);
    assert!(
        !s.contains("/FontFile")
            && !s.contains("/ToUnicode")
            && !s.contains("/Type0")
            && !s.contains("/Info ")
    );
    assert!(!s.lines().any(|l| l.ends_with(" c")));
    let bytes =
        pdf::to_pdf_with_alt(page(&[dot(true)]), Default::default(), "Point").unwrap();
    let s = String::from_utf8_lossy(&bytes);
    assert_eq!(s.lines().filter(|l| l.ends_with(" c")).count(), 4);
    assert!(s.contains("/Alt (Point)"));
}

#[test]
fn invalid_pages_and_pens_do_not_produce_partial_documents() {
    assert!(pdf::to_pdf_pages(&[]).unwrap_err().contains("one PDF page"));
    let empty = Drawing {
        bounds: Bounds::ORIGIN,
        ..page(&[])
    };
    assert!(
        pdf::to_pdf_pages(&[page(&[]), empty])
            .unwrap_err()
            .contains("positive")
    );
    let bad = Item::Line {
        pts: vec![P::new(0., 0.), P::new(5., 5.)],
        closed: false,
        style: Style {
            stroke: Some(BLUE),
            width: -2.,
            ..Style::default()
        },
    };
    assert!(
        pdf::to_pdf(page(&[bad]))
            .unwrap_err()
            .contains("line width")
    );
    let clip = Item::Clip {
        region: Box::new(label("x")),
        items: vec![],
    };
    assert!(
        pdf::to_pdf(page(&[clip]))
            .unwrap_err()
            .contains("clip region")
    );
    let mut text = label("x");
    if let Item::Text { color, .. } = &mut text {
        color.a = f32::NAN;
    }
    assert!(
        pdf::to_pdf(page(&[text]))
            .unwrap_err()
            .contains("non-finite")
    );
}

#[cfg(feature = "png")]
#[test]
fn only_translucent_images_get_an_alpha_plane() {
    use helixdraw_render::png::Raster;
    let fig = page(&[]);
    let opaque = Raster::from_rgba(fig.bounds, 1, 1, &[255, 0, 0, 255]).unwrap();
    let alpha = Raster::from_rgba(fig.bounds, 16, 16, &[0, 255, 0, 128].repeat(256))
        .unwrap()
        .interpolate(true)
        .place(90., true, false, Some(fig.bounds))
        .unwrap();
    let bytes = pdf::to_pdf_with_rasters_and_metadata(
        fig,
        &[(0, &opaque), (0, &alpha)],
        Default::default(),
        Some("Layers"),
    )
    .unwrap();
    let s = String::from_utf8_lossy(&bytes);
    assert_eq!(s.matches("/Subtype /Image").count(), 3);
    assert_eq!(s.matches("/ColorSpace /DeviceGray").count(), 1);
    let masks = s.lines().filter(|line| {
        line.trim_start().starts_with("/SMask ") && line.ends_with(" 0 R")
    });
    assert_eq!(masks.count(), 1);
    assert!(s.contains("/Interpolate true"));
    assert_eq!(s.matches("/Filter /FlateDecode").count(), 2);
    assert!(
        pdf::to_pdf_with_rasters(fig, &[(1, &opaque)])
            .unwrap_err()
            .contains("index")
    );
}

#[test]
fn quadratic_formula_contours_restart_at_the_closed_subpath_origin() {
    use helixdraw_render::ir::MathPath::*;
    let parts = MathLayout {
        width: 2.,
        height: 0.75,
        depth: 0.25,
        baseline: 0.75,
        axis: 0.25,
        items: vec![MathDraw::Path {
            x: 0.25,
            y: 0.25,
            color: BLUE,
            fill: false,
            commands: vec![
                MoveTo { x: 0., y: 0. },
                LineTo { x: 0.5, y: 0.5 },
                Close,
                QuadTo {
                    x1: 0.5,
                    y1: 0.75,
                    x: 1.,
                    y: 0.,
                },
                CubicTo {
                    x1: 1.25,
                    y1: 0.,
                    x2: 1.5,
                    y2: 0.5,
                    x: 1.75,
                    y: 0.5,
                },
                Close,
                LineTo { x: 0.25, y: 0. },
            ],
        }],
    };
    let formula = Item::Math {
        pos: P::new(4., 8.),
        anchor: Anchor::West,
        latex: String::new(),
        size: 12.,
        color: BLUE,
        rotate: 0.,
        style: MathStyle::Inline,
        metrics: parts.metrics(12.),
        parts,
    };
    let bytes = pdf::to_pdf(page(&[formula])).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    // After closing, the quadratic starts at (7,14) with control (13,5).
    // The equivalent cubic takes two thirds of each leg towards that control.
    assert!(out.contains(
        "7 14 m\n13 8 l\nh\n11 8 15 8 19 14 c\n22 14 25 8 28 8 c\nh\n10 14 l"
    ));
    assert!(out.lines().any(|line| line == "S"));
    assert!(!out.contains("/FontFile"));
}

#[test]
fn a_missing_glyph_on_a_later_page_identifies_the_face_and_codepoint() {
    let first = [label("Title")];
    for (family, name) in [(Face::Ui, "sans-serif"), (Face::Serif, "serif")] {
        for (cut, weight) in [
            (Cut::Plain, "plain"),
            (Cut::Bold, "bold"),
            (Cut::Italic, "italic"),
            (Cut::BoldItalic, "bold-italic"),
        ] {
            let mut bad = label("x🌱");
            let Item::Text {
                face, cut: style, ..
            } = &mut bad
            else {
                unreachable!()
            };
            *face = family;
            *style = cut;
            let error = pdf::to_pdf_pages(&[page(&first), page(&[bad])]).unwrap_err();
            assert!(
                error.contains(&format!("the {name} {weight} face")),
                "{error}"
            );
            assert!(error.contains("🌱") && error.contains("U+1F331"), "{error}");
        }
    }
}

#[test]
fn true_type_subset_reduces_font_size_and_keeps_text_mappings() -> Result<(), String> {
    let original = helixdraw_render::ir::font::bytes(Font::builtin());
    let font = Font::from_bytes(original)?;
    let items = [label(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
    )];
    let bytes = pdf::to_pdf(Drawing {
        font: &font,
        ..page(&items)
    })?;
    let pdf = String::from_utf8_lossy(&bytes);
    let size = pdf
        .split_once("/Length1 ")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(
        size > 0 && size * 2 < original.len(),
        "{size} of {}",
        original.len()
    );
    assert!(pdf.contains("/ToUnicode") && pdf.contains("/Identity-H"));
    assert!(pdf.contains("/CIDFontType2") && pdf.contains("/FontFile2"));
    Ok(())
}

#[test]
fn cff_font_uses_a_cid_type_zero_font_and_a_raw_cff_stream() -> Result<(), String> {
    let font = Font::from_bytes(include_bytes!("fixtures/cff-subset.otf"))?;
    let items = [label("Hello")];
    let bytes = pdf::to_pdf(Drawing {
        font: &font,
        ..page(&items)
    })?;
    let pdf = String::from_utf8_lossy(&bytes);
    assert!(pdf.lines().any(|l| l.trim() == "/Subtype /CIDFontType0"));
    assert!(pdf.contains("/Subtype /CIDFontType0C"));
    assert!(pdf.contains("/FontFile3"));
    assert!(!pdf.contains("/CIDFontType2") && !pdf.contains("/CIDToGIDMap"));
    Ok(())
}

#[test]
fn a_missing_glyph_in_an_attached_bold_font_cannot_use_the_plain_face()
-> Result<(), String> {
    let bold = Font::from_bytes(include_bytes!("fixtures/cff-subset.otf"))?;
    let family = Font::builtin().clone().with_bold(bold);
    let mut items = [label("x")];
    let draw = |items: &[Item]| {
        pdf::to_pdf(Drawing {
            font: &family,
            ..page(items)
        })
    };
    draw(&items)?;
    let Item::Text { cut, .. } = &mut items[0] else {
        unreachable!()
    };
    *cut = Cut::Bold;
    let error = draw(&items).unwrap_err();
    assert!(
        error.contains("bold face") && error.contains("U+0078"),
        "{error}"
    );
    Ok(())
}

/// Give A and B the same glyph using a small replacement Unicode cmap.
fn font_with_aliased_characters() -> Font {
    let mut bytes = helixdraw_render::ir::font::bytes(Font::builtin()).to_vec();
    let gid = ttf_parser::Face::parse(&bytes, 0)
        .unwrap()
        .glyph_index('A')
        .unwrap()
        .0;
    let tables = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
    let record = (0..tables)
        .map(|i| 12 + i * 16)
        .find(|at| &bytes[*at..*at + 4] == b"cmap")
        .unwrap();
    let offset = bytes.len() as u32;
    let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12];
    cmap.extend_from_slice(&12u16.to_be_bytes());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&40u32.to_be_bytes());
    cmap.extend_from_slice(&0u32.to_be_bytes());
    cmap.extend_from_slice(&2u32.to_be_bytes());
    for ch in ['A', 'B'] {
        cmap.extend_from_slice(&(ch as u32).to_be_bytes());
        cmap.extend_from_slice(&(ch as u32).to_be_bytes());
        cmap.extend_from_slice(&u32::from(gid).to_be_bytes());
    }
    bytes[record + 8..record + 12].copy_from_slice(&offset.to_be_bytes());
    bytes[record + 12..record + 16].copy_from_slice(&(cmap.len() as u32).to_be_bytes());
    bytes.extend(cmap);
    Font::from_bytes(&bytes).unwrap()
}

#[test]
fn aliased_text_keeps_one_cid_and_preserves_the_original_runs() {
    let font = font_with_aliased_characters();
    assert!(font.measured('A') && font.measured('B'));
    for (runs, mapping, replacement) in [
        (&["AB"][..], "0042", "AB"),
        (&["A", "B"][..], "0042", "A"),
        (&["A", "B", "A"][..], "0041", "B"),
    ] {
        let items: Vec<_> = runs
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let mut item = label(text);
                let Item::Text { pos, .. } = &mut item else {
                    unreachable!()
                };
                pos.x += index as f32 * 20.;
                item
            })
            .collect();
        let bytes = pdf::to_pdf(Drawing {
            font: &font,
            ..page(&items)
        })
        .unwrap();
        let out = String::from_utf8_lossy(&bytes);
        assert!(
            out.contains(&format!("1 beginbfchar\n<0001> <{mapping}>")),
            "{runs:?}"
        );
        assert_eq!(out.matches("/ActualText").count(), 1);
        assert!(
            out.contains(&format!("/ActualText ({replacement})")),
            "{runs:?}"
        );
        assert!(out.contains("BDC") && out.contains("EMC"));
    }
}

#[test]
fn nonfinite_text_line_and_gradient_values_fail_on_a_valid_page() {
    use helixdraw_render::ir::Paint;
    let mut bad_size = label("x");
    let Item::Text { size, .. } = &mut bad_size else {
        unreachable!()
    };
    // A negative infinity must fail validation before the zero-size shortcut.
    *size = f32::NEG_INFINITY;
    let line = Item::Line {
        pts: vec![P::new(0., 0.), P::new(f32::NAN, 10.)],
        closed: false,
        style: Style {
            stroke: Some(BLUE),
            ..Style::default()
        },
    };
    let gradient = Item::Rect {
        min: P::new(0., 0.),
        max: P::new(10., 10.),
        radius: 0.,
        style: Style {
            fill: Some(Paint::Shade {
                top: BLUE,
                bottom: Rgba::with_alpha(1., 0., 0., f32::NAN),
                angle: 0.,
            }),
            ..Style::default()
        },
    };
    for item in [bad_size, line, gradient] {
        let error = pdf::to_pdf(page(std::slice::from_ref(&item))).unwrap_err();
        assert!(
            error.contains("contains a non-finite number"),
            "{item:?}: {error}"
        );
    }
}

#[cfg(feature = "png")]
#[test]
fn noisy_opaque_image_keeps_raw_rgb() {
    use helixdraw_render::png::{self, Layer};
    let bounds = Bounds {
        min: P::new(0., 0.),
        max: P::new(64., 64.),
    };
    let view = Drawing {
        bounds,
        ..page(&[])
    };
    // Repeatable RGB noise is larger after deflation. No alpha plane is needed.
    let mut seed = 42u32;
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for _ in 0..4096 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        rgba.extend([seed as u8, (seed >> 8) as u8, (seed >> 16) as u8, 255]);
    }
    let input = Layer::Raster {
        bounds,
        width: 64,
        height: 64,
        rgba: &rgba,
    };
    let raster = png::rasterize(view.font, bounds, 1, &[input]).unwrap();
    let bytes = pdf::to_pdf_with_rasters(view, &[(0, &raster)]).unwrap();
    let doc = String::from_utf8_lossy(&bytes);
    assert!(!doc.contains("/FlateDecode") && !doc.contains("/SMask"));
    assert!(doc.contains("/Length 12288"));
    let expected: Vec<_> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    assert!(bytes.windows(expected.len()).any(|data| data == expected));
}

#[test]
fn a_single_page_is_deterministic_and_omits_unrequested_metadata() {
    let items = [
        Item::Line {
            pts: vec![P::new(0., 0.), P::new(55., 0.)],
            closed: false,
            style: Style {
                stroke: Some(BLUE),
                width: 2.,
                ..Style::default()
            },
        },
        label("Hi"),
    ];
    let view = page(&items);
    let bytes = pdf::to_pdf(view).unwrap();
    assert!(bytes.starts_with(b"%PDF-") && bytes.trim_ascii_end().ends_with(b"%%EOF"));
    assert_eq!(bytes, pdf::to_pdf(view).unwrap());
    assert_eq!(bytes, pdf::to_pdf_pages(&[view]).unwrap());
    assert_eq!(
        bytes,
        pdf::to_pdf_with_metadata(view, PdfMetadata::default()).unwrap()
    );
    assert!(!String::from_utf8_lossy(&bytes).contains("/Info "));
    let title = PdfMetadata {
        title: Some("Hi"),
        ..Default::default()
    };
    let titled = pdf::to_pdf_with_metadata(view, title).unwrap();
    let out = String::from_utf8_lossy(&titled);
    assert!(out.contains("/Info ") && out.contains("/Title (Hi)"));
    assert!(!out.contains("/Subject") && !out.contains("/Author"));
}

#[test]
fn media_boxes_follow_page_order_and_fonts_are_shared_only_within_a_family() {
    let first = [label("Alpha")];
    let second = [label("Beta")];
    let landscape = Drawing {
        bounds: Bounds {
            min: P::new(-10., -5.),
            max: P::new(110., 55.),
        },
        ..page(&first)
    };
    let portrait = Drawing {
        bounds: Bounds {
            min: P::new(0., 0.),
            max: P::new(60., 120.),
        },
        font: Font::builtin_serif(),
        items: &second,
    };
    let views = [landscape, portrait, landscape];
    let bytes = pdf::to_pdf_pages(&views).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    assert_eq!(out.matches("/ToUnicode").count(), 2);
    assert_eq!(out.matches("/FontFile2").count(), 2);
    assert_eq!(out.matches("/MediaBox [").count(), views.len());
    let points = 72. / (2.54 * 60.);
    for (view, dict) in views.iter().zip(out.split("/MediaBox [").skip(1)) {
        let fields = dict
            .split_once(']')
            .unwrap()
            .0
            .split_whitespace()
            .map(|s| s.parse::<f32>().unwrap())
            .collect::<Vec<_>>();
        let (w, h) = view.size();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields[..2], [0., 0.]);
        assert!((fields[2] - w * points).abs() < 0.001, "{fields:?}");
        assert!((fields[3] - h * points).abs() < 0.001, "{fields:?}");
    }
}

#[cfg(feature = "png")]
#[test]
fn only_the_second_page_has_image_resources() {
    use helixdraw_render::png::Raster;
    let items = [label("Report")];
    let view = page(&items);
    let r = Raster::from_rgba(view.bounds, 1, 1, &[200, 0, 0, 255]).unwrap();
    let mut pages = [PdfPage::new(view), PdfPage::new(view)];
    pages[0].alt = Some("Cover");
    pages[1].alt = Some("Heatmap");
    let images = [(0, &r)];
    pages[1].images = &images;
    let bytes = pdf::to_pdf_document(&pages, Default::default()).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    assert_eq!(out.matches("/Subtype /Image").count(), 1);
    let dicts = out
        .split("endobj")
        .filter(|obj| obj.contains("/MediaBox"))
        .collect::<Vec<_>>();
    assert_eq!(dicts.len(), 2);
    assert!(!dicts[0].contains("/XObject"));
    assert!(dicts[1].contains("/XObject"));
    let invalid = [(items.len() + 1, &r)];
    pages[1].images = &invalid;
    assert!(
        pdf::to_pdf_document(&pages, Default::default())
            .unwrap_err()
            .contains("index")
    );
}
