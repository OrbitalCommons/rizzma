//! Integration tests for caller-supplied fonts (`FontSource::from_bytes`,
//! `FontSource::try_register_face`, `Figure::new_with_font`,
//! `Figure::from_pixels_with_font`, `Figure::with_font`, `Figure::set_font`).

use rizzma::core::rcparams::SvgFontType;
use rizzma::figure::{PolarAxes, SkyAxes, SkyProjection};
use rizzma::skia::SkiaRenderer;
use rizzma::text::{FontError, FontSource};
use rizzma::{Figure, RcParams};

/// Build a minimal, spec-valid TrueType (`.ttf`) font in memory with
/// controllable metrics and simple rectangular glyph outlines.
///
/// Using an extreme `advance_width` (e.g. 2400 at `units_per_em = 1000`) makes
/// layout and raster/vector differences against DejaVu Sans unmistakable in
/// every text path without committing binary font fixtures to the repository.
fn build_minimal_ttf(
    family_name: Option<&str>,
    units_per_em: u16,
    advance_width: u16,
    ascender: i16,
    descender: i16,
    chars: &[char],
) -> Vec<u8> {
    let mut sorted_chars: Vec<u16> = chars
        .iter()
        .copied()
        .map(|c| u16::try_from(u32::from(c)).expect("BMP codepoint"))
        .collect();
    sorted_chars.sort_unstable();
    sorted_chars.dedup();

    let num_glyphs: u16 = 1 + u16::try_from(sorted_chars.len()).expect("glyph count");

    // --- head (54 bytes) ---
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes()); // major/minor
    head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes()); // magicNumber
    head[18..20].copy_from_slice(&units_per_em.to_be_bytes());
    head[36..38].copy_from_slice(&0_i16.to_be_bytes()); // xMin
    head[38..40].copy_from_slice(&descender.to_be_bytes()); // yMin
    head[40..42].copy_from_slice(&(advance_width as i16).to_be_bytes()); // xMax
    head[42..44].copy_from_slice(&ascender.to_be_bytes()); // yMax
    head[50..52].copy_from_slice(&1_i16.to_be_bytes()); // indexToLocFormat = 1 (long)

    // --- hhea (36 bytes) ---
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&ascender.to_be_bytes());
    hhea[6..8].copy_from_slice(&descender.to_be_bytes());
    hhea[10..12].copy_from_slice(&advance_width.to_be_bytes()); // advanceWidthMax
    hhea[34..36].copy_from_slice(&num_glyphs.to_be_bytes()); // numberOfHMetrics

    // --- maxp (32 bytes, version 1.0 for TrueType outlines) ---
    let mut maxp = vec![0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&num_glyphs.to_be_bytes());
    maxp[6..8].copy_from_slice(&4_u16.to_be_bytes()); // maxPoints
    maxp[8..10].copy_from_slice(&1_u16.to_be_bytes()); // maxContours

    // --- hmtx ---
    let mut hmtx = Vec::with_capacity(usize::from(num_glyphs) * 4);
    for _ in 0..num_glyphs {
        hmtx.extend_from_slice(&advance_width.to_be_bytes());
        hmtx.extend_from_slice(&0_i16.to_be_bytes()); // lsb
    }

    // --- glyf & loca ---
    // Simple 4-corner rectangle glyph: (100, 0) -> (w, 0) -> (w, h) -> (100, h).
    let box_x1 = (i16::try_from(advance_width).unwrap_or(1000) - 100).max(200);
    let box_y1 = ascender.max(200);
    let mut rect_glyph = Vec::new();
    rect_glyph.extend_from_slice(&1_i16.to_be_bytes()); // numberOfContours = 1
    rect_glyph.extend_from_slice(&100_i16.to_be_bytes()); // xMin
    rect_glyph.extend_from_slice(&0_i16.to_be_bytes()); // yMin
    rect_glyph.extend_from_slice(&box_x1.to_be_bytes()); // xMax
    rect_glyph.extend_from_slice(&box_y1.to_be_bytes()); // yMax
    rect_glyph.extend_from_slice(&3_u16.to_be_bytes()); // endPtsOfContours[0] = 3
    rect_glyph.extend_from_slice(&0_u16.to_be_bytes()); // instructionLength = 0
    // 4 on-curve points, 16-bit signed deltas (flag = 0x01 only).
    rect_glyph.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    // x deltas: +100, +(box_x1 - 100), 0, -(box_x1 - 100)
    let dx = box_x1 - 100;
    rect_glyph.extend_from_slice(&100_i16.to_be_bytes());
    rect_glyph.extend_from_slice(&dx.to_be_bytes());
    rect_glyph.extend_from_slice(&0_i16.to_be_bytes());
    rect_glyph.extend_from_slice(&(-dx).to_be_bytes());
    // y deltas: 0, 0, +box_y1, 0
    rect_glyph.extend_from_slice(&0_i16.to_be_bytes());
    rect_glyph.extend_from_slice(&0_i16.to_be_bytes());
    rect_glyph.extend_from_slice(&box_y1.to_be_bytes());
    rect_glyph.extend_from_slice(&0_i16.to_be_bytes());
    while rect_glyph.len() % 4 != 0 {
        rect_glyph.push(0);
    }

    let mut glyf = Vec::new();
    let mut loca = Vec::with_capacity((usize::from(num_glyphs) + 1) * 4);
    // Glyph 0 (.notdef): empty outline.
    loca.extend_from_slice(&0_u32.to_be_bytes());
    loca.extend_from_slice(&0_u32.to_be_bytes());
    for &cp in &sorted_chars {
        if cp == u16::from(b' ') {
            // Space advances the pen without an inked outline.
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        } else {
            glyf.extend_from_slice(&rect_glyph);
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        }
    }

    // --- cmap (format 4, one segment per mapped codepoint + sentinel 0xFFFF) ---
    let seg_count = u16::try_from(sorted_chars.len() + 1).expect("seg count");
    let seg_count_x2 = seg_count * 2;
    let mut subtable = Vec::new();
    subtable.extend_from_slice(&4_u16.to_be_bytes()); // format = 4
    let len_pos = subtable.len();
    subtable.extend_from_slice(&0_u16.to_be_bytes()); // length placeholder
    subtable.extend_from_slice(&0_u16.to_be_bytes()); // language
    subtable.extend_from_slice(&seg_count_x2.to_be_bytes());
    subtable.extend_from_slice(&2_u16.to_be_bytes()); // searchRange
    subtable.extend_from_slice(&0_u16.to_be_bytes()); // entrySelector
    subtable.extend_from_slice(&0_u16.to_be_bytes()); // rangeShift
    // endCode
    for &cp in &sorted_chars {
        subtable.extend_from_slice(&cp.to_be_bytes());
    }
    subtable.extend_from_slice(&0xFFFF_u16.to_be_bytes());
    subtable.extend_from_slice(&0_u16.to_be_bytes()); // reservedPad
    // startCode
    for &cp in &sorted_chars {
        subtable.extend_from_slice(&cp.to_be_bytes());
    }
    subtable.extend_from_slice(&0xFFFF_u16.to_be_bytes());
    // idDelta: gid = (cp + idDelta) mod 65536
    for (idx, &cp) in sorted_chars.iter().enumerate() {
        let gid = u16::try_from(idx + 1).expect("gid");
        let delta = gid.wrapping_sub(cp);
        subtable.extend_from_slice(&delta.to_be_bytes());
    }
    subtable.extend_from_slice(&1_u16.to_be_bytes()); // sentinel maps 0xFFFF -> 0
    // idRangeOffset (all zero)
    for _ in 0..seg_count {
        subtable.extend_from_slice(&0_u16.to_be_bytes());
    }
    let subtable_len = u16::try_from(subtable.len()).expect("cmap subtable len");
    subtable[len_pos..len_pos + 2].copy_from_slice(&subtable_len.to_be_bytes());

    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0_u16.to_be_bytes()); // version
    cmap.extend_from_slice(&1_u16.to_be_bytes()); // numTables = 1
    cmap.extend_from_slice(&3_u16.to_be_bytes()); // platformID = Windows
    cmap.extend_from_slice(&1_u16.to_be_bytes()); // encodingID = Unicode BMP
    cmap.extend_from_slice(&12_u32.to_be_bytes()); // offset
    cmap.extend_from_slice(&subtable);

    // --- optional name table (platform 3, encoding 1, English US, nameID 1) ---
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
    ];

    if let Some(family) = family_name {
        let utf16: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut name = Vec::new();
        name.extend_from_slice(&0_u16.to_be_bytes()); // format = 0
        name.extend_from_slice(&1_u16.to_be_bytes()); // count = 1
        name.extend_from_slice(&18_u16.to_be_bytes()); // stringOffset = 6 + 12
        // NameRecord: platformID=3, encodingID=1, languageID=0x0409, nameID=1 (FAMILY)
        name.extend_from_slice(&3_u16.to_be_bytes());
        name.extend_from_slice(&1_u16.to_be_bytes());
        name.extend_from_slice(&0x0409_u16.to_be_bytes());
        name.extend_from_slice(&1_u16.to_be_bytes());
        name.extend_from_slice(&(u16::try_from(utf16.len()).expect("name len")).to_be_bytes());
        name.extend_from_slice(&0_u16.to_be_bytes()); // offset into storage
        name.extend_from_slice(&utf16);
        tables.push((*b"name", name));
    }

    tables.sort_by_key(|(tag, _)| *tag);

    let num_tables = u16::try_from(tables.len()).expect("num tables");
    let header_len = 12 + usize::from(num_tables) * 16;

    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000_u32.to_be_bytes()); // sfntVersion (TrueType)
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes()); // searchRange
    out.extend_from_slice(&0_u16.to_be_bytes()); // entrySelector
    out.extend_from_slice(&0_u16.to_be_bytes()); // rangeShift

    let mut offset = header_len;
    for (tag, data) in &tables {
        let len = u32::try_from(data.len()).expect("table len");
        out.extend_from_slice(tag);
        out.extend_from_slice(&0_u32.to_be_bytes()); // checksum (ignored by ttf-parser)
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        offset += (data.len() + 3) & !3;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    out
}

fn wide_ascii_ttf() -> Vec<u8> {
    let ascii: Vec<char> = (' '..='~').collect();
    build_minimal_ttf(Some("TestWideFont"), 1000, 2400, 1200, -300, &ascii)
}

fn greek_fallback_ttf() -> Vec<u8> {
    build_minimal_ttf(
        Some("TestGreekFallback"),
        1000,
        1800,
        1000,
        -200,
        &['α', 'β', '∑', '−', '×', '°'],
    )
}

#[test]
fn invalid_and_web_compressed_fonts_return_errors_never_panic() {
    assert_eq!(
        FontSource::from_bytes(&[][..]).err(),
        Some(FontError::Empty)
    );

    let woff = b"wOFF\x00\x01\x00\x00fake woff payload";
    assert_eq!(
        FontSource::from_bytes(&woff[..]).err(),
        Some(FontError::UnsupportedFormat("WOFF"))
    );

    let woff2 = b"wOF2\x00\x01\x00\x00fake woff2 payload";
    assert_eq!(
        FontSource::from_bytes(&woff2[..]).err(),
        Some(FontError::UnsupportedFormat("WOFF2"))
    );

    assert!(matches!(
        FontSource::from_bytes(&b"not a font at all"[..]),
        Err(FontError::InvalidFont(_))
    ));

    // Truncated valid TTF at multiple cut points must return an error, never panic.
    let valid = wide_ascii_ttf();
    for cut in [1, 4, 12, 24, valid.len() / 3, valid.len() / 2] {
        assert!(
            matches!(
                FontSource::from_bytes(valid[..cut].to_vec()),
                Err(FontError::InvalidFont(_))
            ),
            "expected InvalidFont for truncated slice of len {cut}"
        );
    }

    // Zero units_per_em is rejected by ttf-parser as a malformed head table.
    let zero_upem = build_minimal_ttf(Some("Bad"), 0, 1000, 800, -200, &['A']);
    assert!(matches!(
        FontSource::from_bytes(zero_upem),
        Err(FontError::InvalidFont(_))
    ));

    // try_register_face rejects the same bad inputs without mutating the source.
    let mut src = FontSource::from_bytes(valid).expect("valid wide font");
    assert_eq!(src.len(), 1);
    assert_eq!(src.try_register_face(&[][..]), Err(FontError::Empty));
    assert_eq!(
        src.try_register_face(&woff2[..]),
        Err(FontError::UnsupportedFormat("WOFF2"))
    );
    assert_eq!(src.len(), 1);
}

#[test]
fn primary_family_name_and_fallback_chain() {
    assert_eq!(
        FontSource::dejavu_sans().primary_family_name().as_deref(),
        Some("DejaVu Sans")
    );
    assert_eq!(FontSource::new().primary_family_name(), None);

    let nameless = build_minimal_ttf(None, 1000, 1000, 800, -200, &['A']);
    let nameless_src = FontSource::from_bytes(nameless).expect("nameless valid ttf");
    assert_eq!(nameless_src.primary_family_name(), None);

    let mut font = FontSource::from_bytes(wide_ascii_ttf()).expect("wide font");
    assert_eq!(font.primary_family_name().as_deref(), Some("TestWideFont"));

    // Metrics reflect our extreme advance (2400 / 1000 * 20 = 48 px per glyph).
    let ab_ext = font.measure("AB", 20.0);
    assert!((ab_ext.width - 96.0).abs() < 1e-6, "got {}", ab_ext.width);
    assert!((ab_ext.ascent - 24.0).abs() < 1e-6);
    assert!((ab_ext.descent - 6.0).abs() < 1e-6);

    // Missing glyph 'α' is silently skipped when only the primary face is registered.
    assert!(!font.has_glyph('α'));
    let skipped = font.measure("AαB", 20.0);
    assert!((skipped.width - ab_ext.width).abs() < 1e-6);
    let path_ab = font.text_to_path("AB", 20.0, [0.0, 0.0]);
    let path_skipped = font.text_to_path("AαB", 20.0, [0.0, 0.0]);
    assert_eq!(path_ab.vertices().len(), path_skipped.vertices().len());

    // Registering a fallback face supplies 'α' (advance 1800 / 1000 * 20 = 36 px).
    font.try_register_face(greek_fallback_ttf())
        .expect("register greek fallback");
    assert_eq!(font.len(), 2);
    assert!(font.has_glyph('α'));
    assert_eq!(font.primary_family_name().as_deref(), Some("TestWideFont"));

    let with_fb = font.measure("AαB", 20.0);
    assert!(
        (with_fb.width - (96.0 + 36.0)).abs() < 1e-6,
        "expected 132.0, got {}",
        with_fb.width
    );
    let path_with_fb = font.text_to_path("AαB", 20.0, [0.0, 0.0]);
    assert!(
        path_with_fb.vertices().len() > path_ab.vertices().len(),
        "fallback glyph should add outline vertices"
    );
}

#[test]
fn figure_constructors_and_mutators_preserve_sizing_and_font() {
    let font = FontSource::from_bytes(wide_ascii_ttf()).expect("wide font");
    let fig = Figure::from_pixels_with_font(420, 280, font);
    assert_eq!(fig.size_px(), (420.0, 280.0));
    assert_eq!(fig.raster_size(), (420, 280));
    assert_eq!(
        fig.font().primary_family_name().as_deref(),
        Some("TestWideFont")
    );

    let mut fig2 = Figure::new(4.0, 3.0);
    assert_eq!(
        fig2.font().primary_family_name().as_deref(),
        Some("DejaVu Sans")
    );
    fig2.set_font(FontSource::from_bytes(wide_ascii_ttf()).unwrap());
    assert_eq!(
        fig2.font().primary_family_name().as_deref(),
        Some("TestWideFont")
    );

    let fig3 = Figure::new(4.0, 3.0).with_font(FontSource::from_bytes(wide_ascii_ttf()).unwrap());
    assert_eq!(
        fig3.font().primary_family_name().as_deref(),
        Some("TestWideFont")
    );
}

/// Render the same scene twice — once with default DejaVu Sans, once with
/// `TestWideFont` — and assert that the caller-supplied font actually changes
/// the rendered pixels.
fn assert_font_changes_pixels(label: &str, build: impl Fn(&mut Figure)) {
    let mut default_fig = Figure::new(4.5, 3.5);
    build(&mut default_fig);
    let default_rgba = default_fig.to_rgba8();

    let custom_font = FontSource::from_bytes(wide_ascii_ttf()).expect("wide font");
    let mut custom_fig = Figure::new_with_font(4.5, 3.5, custom_font);
    build(&mut custom_fig);
    let custom_rgba = custom_fig.to_rgba8();

    assert_ne!(
        default_rgba, custom_rgba,
        "text path `{label}` ignored the figure's custom font"
    );
}

#[test]
fn custom_font_reaches_every_figure_text_path() {
    // 1. Ticks + axis title + xlabel + ylabel.
    assert_font_changes_pixels("ticks_and_labels", |fig| {
        let ax = fig.add_axes(0.18, 0.18, 0.72, 0.68);
        ax.plot(&[0.0, 1.0, 2.0], &[0.0, 1.0, 0.5]);
        ax.set_title("Title");
        ax.set_xlabel("X axis");
        ax.set_ylabel("Y axis");
    });

    // 2. Legend.
    assert_font_changes_pixels("legend", |fig| {
        let ax = fig.add_axes(0.15, 0.15, 0.75, 0.75);
        ax.plot(&[0.0, 1.0], &[0.0, 1.0]).set_label("Signal");
        ax.legend_auto();
    });

    // 3. Axes-attached colorbar + figure-level colorbar.
    assert_font_changes_pixels("colorbar", |fig| {
        let ax = fig.add_axes(0.12, 0.15, 0.62, 0.72);
        let data = vec![0.0, 1.0, 2.0, 3.0];
        ax.imshow(&data, 2, 2);
        ax.colorbar(rizzma::Mappable::Image(0)).set_label("Flux");
        fig.colorbar("viridis", 0.0, 10.0);
    });

    // 4. Mathtext (ASCII + superscript + fraction).
    assert_font_changes_pixels("mathtext", |fig| {
        let ax = fig.add_axes(0.15, 0.15, 0.75, 0.75);
        ax.plot(&[0.0, 1.0], &[0.0, 1.0]);
        ax.set_title(r"$x^2 + \frac{1}{2}$");
    });

    // 5. Figure-level decorations: suptitle, supxlabel, supylabel, figtext, axes text & annotate.
    assert_font_changes_pixels("figure_text_and_annotate", |fig| {
        fig.suptitle("Top");
        fig.supxlabel("Bottom");
        fig.supylabel("Side");
        fig.text(0.5, 0.5, "Free");
        let ax = fig.add_axes(0.2, 0.2, 0.65, 0.6);
        ax.plot(&[0.0, 1.0], &[0.0, 1.0]);
        ax.text(0.3, 0.5, "Note");
        ax.annotate("Peak", (0.8, 0.8), (0.4, 0.7));
    });

    // 6. Sky axes inside Figure (set_sky_projection).
    assert_font_changes_pixels("figure_sky_axes", |fig| {
        let ax = fig.add_axes(0.08, 0.12, 0.84, 0.76);
        ax.set_sky_projection(SkyProjection::Mollweide).grid(true);
        ax.plot(&[0.0, 1.0], &[0.0, 0.5]);
        ax.set_title("All-sky");
    });
}

#[test]
fn standalone_sky_and_polar_axes_draw_with_custom_font() {
    let default_font = FontSource::dejavu_sans();
    let custom_font = FontSource::from_bytes(wide_ascii_ttf()).expect("wide font");

    let mut polar = PolarAxes::new();
    polar.plot(&[0.0, 1.5, 3.0], &[0.2, 0.7, 0.5]);
    polar.set_title("Polar");

    let mut r_def = SkiaRenderer::new(320, 320, 100.0);
    polar.draw(&mut r_def, &default_font);
    let mut r_cus = SkiaRenderer::new(320, 320, 100.0);
    polar.draw(&mut r_cus, &custom_font);
    assert_ne!(
        r_def.pixmap().data(),
        r_cus.pixmap().data(),
        "PolarAxes::draw should use the supplied font"
    );

    let mut sky = SkyAxes::new(SkyProjection::Mollweide);
    sky.set_title("Sky");

    let mut s_def = SkiaRenderer::new(400, 240, 100.0);
    sky.draw(&mut s_def, &default_font);
    let mut s_cus = SkiaRenderer::new(400, 240, 100.0);
    sky.draw(&mut s_cus, &custom_font);
    assert_ne!(
        s_def.pixmap().data(),
        s_cus.pixmap().data(),
        "SkyAxes::draw should use the supplied font"
    );
}

#[test]
fn custom_font_svg_path_svg_none_and_pdf() {
    let mut default_fig = Figure::new(4.0, 3.0);
    default_fig
        .add_axes(0.15, 0.15, 0.75, 0.75)
        .set_title("Hello");

    let custom_font = FontSource::from_bytes(wide_ascii_ttf()).expect("wide font");
    let mut custom_fig = Figure::new_with_font(4.0, 3.0, custom_font);
    custom_fig
        .add_axes(0.15, 0.15, 0.75, 0.75)
        .set_title("Hello");

    // SVG with SvgFontType::Path (default): outlines come from the custom font.
    let svg_default_path = default_fig.to_svg();
    let svg_custom_path = custom_fig.to_svg();
    assert_ne!(svg_default_path, svg_custom_path);

    // PDF: outlines come from the custom font and output is a valid PDF.
    let pdf_default = default_fig.to_pdf();
    let pdf_custom = custom_fig.to_pdf();
    assert!(pdf_custom.starts_with(b"%PDF-"));
    assert_ne!(pdf_default, pdf_custom);

    // SVG with SvgFontType::None: default rc.font_family tracks custom font's primary_family_name.
    let rc_none = RcParams {
        svg_fonttype: SvgFontType::None,
        ..RcParams::default()
    };

    default_fig.set_rcparams(rc_none.clone());
    let svg_default_none = default_fig.to_svg();
    assert!(
        svg_default_none.contains("font-family=\"DejaVu Sans\""),
        "default figure SVG should keep DejaVu Sans"
    );

    custom_fig.set_rcparams(rc_none.clone());
    let svg_custom_none = custom_fig.to_svg();
    assert!(
        svg_custom_none.contains("font-family=\"TestWideFont\""),
        "custom font SVG with default rc.font_family should emit TestWideFont"
    );
    assert!(
        !svg_custom_none.contains("font-family=\"DejaVu Sans\""),
        "custom font SVG should not claim DejaVu Sans"
    );

    // Explicit rc.font_family overrides the primary_family_name auto-selection.
    let mut rc_override = rc_none.clone();
    rc_override.font_family = "Explicit Sans".to_string();
    custom_fig.set_rcparams(rc_override);
    let svg_override = custom_fig.to_svg();
    assert!(
        svg_override.contains("font-family=\"Explicit Sans\""),
        "explicit rc.font_family should override font family name"
    );

    // Nameless custom font + default rc.font_family falls back cleanly to "DejaVu Sans".
    let nameless = FontSource::from_bytes(build_minimal_ttf(
        None,
        1000,
        2400,
        1200,
        -300,
        &(' '..='~').collect::<Vec<_>>(),
    ))
    .unwrap();
    let mut nameless_fig = Figure::new_with_font(4.0, 3.0, nameless).with_rcparams(rc_none);
    nameless_fig
        .add_axes(0.15, 0.15, 0.75, 0.75)
        .set_title("Hello");
    assert!(
        nameless_fig
            .to_svg()
            .contains("font-family=\"DejaVu Sans\"")
    );
}
