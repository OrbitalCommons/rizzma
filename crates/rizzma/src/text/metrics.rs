//! Single-line text measurement.
//!
//! Computes the advance width and vertical metrics of a single line of text at a
//! given pixel size. This is the rizzma analog of matplotlib's
//! `RendererBase.get_text_width_height_descent`.
//!
//! Scope: a single line, left-to-right, with no complex-script shaping,
//! ligatures, or bidi. Each character contributes its horizontal advance from
//! the font's `hmtx` table, plus the pairwise `kern`-table adjustment against
//! the preceding glyph, so measured widths match matplotlib/FreeType kerning.
//! Multiline layout, complex script shaping, and bidi reordering are explicitly
//! out of scope for now.

use crate::text::font::{FontSource, horizontal_kerning};

/// The measured extent of a single line of text, in **pixels at the requested
/// font size**.
///
/// All fields are non-negative. `height` equals `ascent + descent` and gives the
/// font's vertical line extent (it is a font-level quantity, independent of which
/// glyphs are present).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextExtent {
    /// Total advance width of the line, in pixels.
    pub width: f64,
    /// Vertical extent of the line (`ascent + descent`), in pixels.
    pub height: f64,
    /// Distance from the baseline to the top of the line, in pixels. Positive.
    pub ascent: f64,
    /// Distance from the baseline to the bottom of the line, in pixels.
    /// Non-negative (zero for fonts that declare no descent).
    pub descent: f64,
}

impl FontSource {
    /// Measures a single line of `text` rendered at `font_size_px` pixels.
    ///
    /// The returned [`TextExtent`] is expressed in pixels at the given size. The
    /// width is the sum of per-character horizontal advances from the primary
    /// face, scaled from font design units by `font_size_px / units_per_em`. The
    /// vertical metrics come from the face's horizontal header (`hhea`):
    /// `ascent` is positive-up, `descent` is reported as a non-negative
    /// magnitude.
    ///
    /// An empty string yields a zero-width extent (the vertical metrics still
    /// reflect the font). If no face is registered or the primary face fails to
    /// parse, an all-zero extent is returned.
    ///
    /// Shaping, kerning, ligatures, bidi, and multiline layout are out of scope;
    /// see the module docs.
    #[must_use]
    pub fn measure(&self, text: &str, font_size_px: f64) -> TextExtent {
        let Some(face) = self.primary_face() else {
            return TextExtent {
                width: 0.0,
                height: 0.0,
                ascent: 0.0,
                descent: 0.0,
            };
        };

        let units_per_em = f64::from(face.units_per_em());
        if units_per_em <= 0.0 {
            return TextExtent {
                width: 0.0,
                height: 0.0,
                ascent: 0.0,
                descent: 0.0,
            };
        }
        let scale = font_size_px / units_per_em;

        let mut primary_units: f64 = 0.0;
        let mut fallback_px: f64 = 0.0;
        let mut prev: Option<(usize, ttf_parser::GlyphId)> = None;
        let mut fallbacks: Option<Vec<Option<ttf_parser::Face<'_>>>> = None;
        for ch in text.chars() {
            if let Some(glyph_id) = face
                .glyph_index(ch)
                .filter(|&g| g != ttf_parser::GlyphId(0))
            {
                // Kern this glyph against its predecessor before adding its advance,
                // so pairs like "Ta"/"AV"/"Wa" tuck in exactly as FreeType lays them.
                if let Some((0, prev_gid)) = prev {
                    primary_units += horizontal_kerning(&face, prev_gid, glyph_id);
                }
                if let Some(advance) = face.glyph_hor_advance(glyph_id) {
                    primary_units += f64::from(advance);
                }
                prev = Some((0, glyph_id));
                continue;
            }
            if self.len() <= 1 {
                continue;
            }
            let extra = fallbacks
                .get_or_insert_with(|| (1..self.len()).map(|idx| self.face_at(idx)).collect());
            for (offset, maybe_fb) in extra.iter().enumerate() {
                let Some(fb) = maybe_fb else {
                    continue;
                };
                let fb_upem = f64::from(fb.units_per_em());
                if fb_upem <= 0.0 {
                    continue;
                }
                if let Some(glyph_id) = fb.glyph_index(ch).filter(|&g| g != ttf_parser::GlyphId(0))
                {
                    let face_idx = offset + 1;
                    let fb_scale = font_size_px / fb_upem;
                    if let Some((prev_idx, prev_gid)) = prev {
                        if prev_idx == face_idx {
                            fallback_px += horizontal_kerning(fb, prev_gid, glyph_id) * fb_scale;
                        }
                    }
                    if let Some(advance) = fb.glyph_hor_advance(glyph_id) {
                        fallback_px += f64::from(advance) * fb_scale;
                    }
                    prev = Some((face_idx, glyph_id));
                    break;
                }
            }
        }

        // `hhea` descent is stored negative-down; report it as a magnitude.
        let ascent = f64::from(face.ascender()) * scale;
        let descent = (f64::from(face.descender()) * scale).abs();

        TextExtent {
            width: primary_units * scale + fallback_px,
            height: ascent + descent,
            ascent,
            descent,
        }
    }

    /// The font's line box at `font_size_px`, as `(ascent, descent)` magnitudes
    /// in pixels: the `OS/2` typographic ascender and descender, else the
    /// `hhea` ones — the minimum extent matplotlib 3.11 gives every line of
    /// text when aligning it. All zero when no face parses.
    pub(crate) fn line_box(&self, font_size_px: f64) -> (f64, f64) {
        let Some(face) = self.primary_face() else {
            return (0.0, 0.0);
        };
        let units_per_em = f64::from(face.units_per_em());
        if units_per_em <= 0.0 {
            return (0.0, 0.0);
        }
        let scale = font_size_px / units_per_em;
        let (ascent, descent) = face
            .typographic_ascender()
            .zip(face.typographic_descender())
            .unwrap_or((face.ascender(), face.descender()));
        (
            f64::from(ascent) * scale,
            (f64::from(descent) * scale).abs(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> FontSource {
        FontSource::dejavu_sans()
    }

    #[test]
    fn empty_string_has_zero_width() {
        let extent = source().measure("", 12.0);
        assert_eq!(extent.width, 0.0);
    }

    #[test]
    fn non_empty_has_positive_width() {
        let extent = source().measure("hello", 12.0);
        assert!(extent.width > 0.0, "width was {}", extent.width);
    }

    #[test]
    fn width_scales_monotonically_with_size() {
        let small = source().measure("rizzma", 10.0).width;
        let medium = source().measure("rizzma", 20.0).width;
        let large = source().measure("rizzma", 40.0).width;
        assert!(small < medium, "{small} !< {medium}");
        assert!(medium < large, "{medium} !< {large}");
    }

    #[test]
    fn width_scales_linearly_with_size() {
        let base = source().measure("rizzma", 10.0).width;
        let doubled = source().measure("rizzma", 20.0).width;
        assert!((doubled - 2.0 * base).abs() < 1e-9);
    }

    #[test]
    fn wide_glyphs_exceed_narrow_glyphs() {
        let wide = source().measure("WW", 12.0).width;
        let narrow = source().measure("ii", 12.0).width;
        assert!(wide > narrow, "WW ({wide}) should exceed ii ({narrow})");
    }

    #[test]
    fn vertical_metrics_are_sane() {
        let extent = source().measure("Ag", 12.0);
        assert!(extent.ascent > 0.0, "ascent was {}", extent.ascent);
        assert!(extent.descent >= 0.0, "descent was {}", extent.descent);
        assert!((extent.height - (extent.ascent + extent.descent)).abs() < 1e-9);
    }

    #[test]
    fn kerning_tucks_in_known_pairs() {
        // "VA" is a classic negative-kern pair in DejaVu Sans: the measured pair
        // must be narrower than the sum of the two glyphs' standalone advances.
        let src = source();
        let v = src.measure("V", 100.0).width;
        let a = src.measure("A", 100.0).width;
        let va = src.measure("VA", 100.0).width;
        assert!(
            va < v + a,
            "expected kerning to narrow 'VA' ({va}) below V+A ({})",
            v + a
        );
        // "Ta" kerns more tightly still; sanity-check the ordering.
        let t = src.measure("T", 100.0).width;
        let ta = src.measure("Ta", 100.0).width;
        assert!(ta < t + a, "expected 'Ta' ({ta}) to kern below T+a");
    }

    #[test]
    fn non_kerning_pair_is_plain_sum() {
        // "xx" has no kern pair, so the pair equals twice the glyph advance.
        let src = source();
        let x = src.measure("x", 100.0).width;
        let xx = src.measure("xx", 100.0).width;
        assert!((xx - 2.0 * x).abs() < 1e-9, "xx {xx} != 2*x {}", 2.0 * x);
    }

    #[test]
    fn empty_source_returns_zeroes() {
        let extent = FontSource::new().measure("hello", 12.0);
        assert_eq!(
            extent,
            TextExtent {
                width: 0.0,
                height: 0.0,
                ascent: 0.0,
                descent: 0.0,
            }
        );
    }
}
