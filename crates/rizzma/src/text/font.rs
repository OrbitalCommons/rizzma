//! Embedded-only font sourcing.
//!
//! [`FontSource`] holds one or more font faces parsed from in-memory byte slices.
//! It performs **no** system font discovery, so it builds and runs unchanged on
//! `wasm32-unknown-unknown`. The default source is DejaVu Sans, vendored from
//! matplotlib's `mpl-data` (see `fonts/LICENSE_DEJAVU`).

use std::borrow::Cow;
use std::fmt;

use ttf_parser::{Face, GlyphId, PlatformId, name_id};

/// Errors returned when validating caller-supplied font bytes for a [`FontSource`].
///
/// Only raw TrueType (`.ttf`) and OpenType (`.otf`) font bytes are accepted.
/// Compressed web-font containers (`WOFF` and `WOFF2`) are rejected with
/// [`FontError::UnsupportedFormat`] — fetch raw TTF/OTF bytes or decompress the
/// web font before passing it to [`FontSource::from_bytes`] or
/// [`FontSource::try_register_face`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontError {
    /// The supplied byte slice was empty.
    Empty,
    /// The bytes use a compressed web-font container (`WOFF` or `WOFF2`) rather
    /// than raw TrueType/OpenType tables.
    UnsupportedFormat(&'static str),
    /// The bytes could not be parsed as a valid TrueType/OpenType font face.
    InvalidFont(String),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("font data is empty"),
            Self::UnsupportedFormat(fmt_name) => write!(
                f,
                "{fmt_name} web fonts are not supported; supply raw TTF or OTF bytes instead"
            ),
            Self::InvalidFont(reason) => write!(f, "invalid font data: {reason}"),
        }
    }
}

impl std::error::Error for FontError {}

/// Validate that `bytes` can be parsed as a usable TrueType or OpenType face
/// (index 0).
fn validate_face(bytes: &[u8]) -> Result<(), FontError> {
    if bytes.is_empty() {
        return Err(FontError::Empty);
    }
    if bytes.starts_with(b"wOFF") {
        return Err(FontError::UnsupportedFormat("WOFF"));
    }
    if bytes.starts_with(b"wOF2") {
        return Err(FontError::UnsupportedFormat("WOFF2"));
    }
    Face::parse(bytes, 0).map_err(|e| FontError::InvalidFont(e.to_string()))?;
    Ok(())
}

/// Raw bytes of the vendored DejaVu Sans face, embedded at compile time.
///
/// This is the same TTF matplotlib ships as its default sans-serif font.
#[deprecated(since = "1.14.1", note = "use `dejavu_sans_ttf()`")]
pub static DEJAVU_SANS_TTF: &[u8] = include_bytes!("fonts/DejaVuSans.ttf");

/// Raw bytes of the vendored DejaVu Sans face — the same TTF matplotlib
/// ships as its default sans-serif font.
#[must_use]
pub fn dejavu_sans_ttf() -> &'static [u8] {
    #[allow(deprecated)]
    DEJAVU_SANS_TTF
}

/// A set of embedded font faces usable for text measurement and glyph outlines.
///
/// Faces are byte buffers — either borrowed (`&'static [u8]`) or owned
/// (`Vec<u8>`); a [`Face`] is parsed on demand from each buffer. No filesystem
/// or system font database is touched, which keeps the type usable under
/// `wasm32`.
///
/// Construct the default with [`FontSource::dejavu_sans`], or load your own
/// TrueType/OpenType bytes with [`FontSource::from_bytes`] (and optional
/// fallback faces via [`FontSource::try_register_face`]).
#[derive(Clone, Default)]
pub struct FontSource {
    /// Font file buffers, in registration order. The first entry is the
    /// primary face used for line metrics and searched first for each glyph;
    /// subsequent faces act as fallbacks when an earlier face lacks a glyph.
    faces: Vec<Cow<'static, [u8]>>,
}

impl FontSource {
    /// Creates an empty font source with no faces registered.
    ///
    /// Most callers want [`FontSource::dejavu_sans`] or
    /// [`FontSource::from_bytes`] instead.
    #[must_use]
    pub fn new() -> Self {
        Self { faces: Vec::new() }
    }

    /// Creates a font source backed by the embedded DejaVu Sans face, which
    /// every such source shares rather than copies.
    #[must_use]
    pub fn dejavu_sans() -> Self {
        Self {
            faces: vec![Cow::Borrowed(dejavu_sans_ttf())],
        }
    }

    /// Creates a font source from caller-supplied raw TrueType (`.ttf`) or
    /// OpenType (`.otf`) bytes.
    ///
    /// Accepts either borrowed static bytes (`&'static [u8]`, e.g. from
    /// `include_bytes!`) without copying, or an owned `Vec<u8>` (e.g. fetched
    /// at runtime in a browser). Passing the returned source to
    /// [`crate::Figure::new_with_font`] or
    /// [`crate::Figure::from_pixels_with_font`] avoids referencing the embedded
    /// DejaVu Sans font so link-time optimization can drop it from the binary.
    ///
    /// # Supported formats
    ///
    /// Only raw **TTF** and **OTF** bytes are supported. Web pages commonly
    /// serve **WOFF** or **WOFF2**; those compressed containers are rejected
    /// with [`FontError::UnsupportedFormat`] and must be decompressed (or
    /// served as raw TTF/OTF) first.
    ///
    /// # Missing glyphs
    ///
    /// Characters whose codepoint is absent from all registered faces are
    /// **silently skipped** during layout and rendering (including mathtext
    /// symbols or Unicode punctuation missing from a subsetted font). If your
    /// primary font lacks characters you need, register a fallback face — such
    /// as another TTF/OTF or [`dejavu_sans_ttf()`] — with
    /// [`FontSource::try_register_face`].
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` is empty, is a WOFF/WOFF2 container,
    /// or fails to parse as a valid font face.
    pub fn from_bytes(bytes: impl Into<Cow<'static, [u8]>>) -> Result<Self, FontError> {
        let bytes = bytes.into();
        validate_face(&bytes)?;
        Ok(Self { faces: vec![bytes] })
    }

    /// Validates and registers an additional face from raw TrueType (`.ttf`) or
    /// OpenType (`.otf`) bytes.
    ///
    /// The first registered face remains the primary face (supplying line
    /// metrics and searched first for every character). Faces registered
    /// afterward act as fallbacks in registration order whenever an earlier
    /// face lacks a glyph for a codepoint. Characters missing from all
    /// registered faces are silently skipped.
    ///
    /// Accepts `&'static [u8]` without copying or an owned `Vec<u8>`. WOFF and
    /// WOFF2 containers are rejected with [`FontError::UnsupportedFormat`].
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` is empty, is a WOFF/WOFF2 container,
    /// or fails to parse as a valid font face.
    pub fn try_register_face(
        &mut self,
        bytes: impl Into<Cow<'static, [u8]>>,
    ) -> Result<(), FontError> {
        let bytes = bytes.into();
        validate_face(&bytes)?;
        self.faces.push(bytes);
        Ok(())
    }

    /// Registers an additional face from raw TrueType/OpenType bytes.
    ///
    /// The bytes are copied into the source so the caller need not keep them
    /// alive. The newly added face becomes available as a fallback; the first
    /// registered face remains the primary one. Prefer
    /// [`FontSource::try_register_face`] to validate the bytes up front.
    pub fn register_face(&mut self, data: &[u8]) {
        self.faces.push(Cow::Owned(data.to_vec()));
    }

    /// Returns the number of registered faces.
    #[must_use]
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Returns `true` if no faces are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Returns the family name declared in the primary face's `name` table, if
    /// present and decodable.
    ///
    /// Prefers the OpenType typographic family name (ID 16), falling back to
    /// the legacy family name (ID 1). Returns `None` when no face is
    /// registered, the primary face fails to parse, or the `name` table
    /// contains no decodable family entry.
    #[must_use]
    pub fn primary_family_name(&self) -> Option<String> {
        let face = self.primary_face()?;
        extract_family_name(&face, name_id::TYPOGRAPHIC_FAMILY)
            .or_else(|| extract_family_name(&face, name_id::FAMILY))
    }

    /// Returns `true` when any registered face has a non-`.notdef` glyph for
    /// `ch`.
    ///
    /// Callers can use this to detect missing codepoints and fall back to an
    /// alternative character before laying out geometry. Returns `false` when
    /// no face is registered or none of the faces map `ch` to a glyph.
    #[must_use]
    pub fn has_glyph(&self, ch: char) -> bool {
        self.faces.iter().any(|bytes| {
            Face::parse(bytes, 0)
                .ok()
                .and_then(|face| face.glyph_index(ch))
                .is_some_and(|gid| gid != GlyphId(0))
        })
    }

    /// Parses and returns the primary (first-registered) face, if any.
    ///
    /// Returns `None` when no face is registered or the primary buffer fails to
    /// parse as a valid font.
    #[must_use]
    pub(crate) fn primary_face(&self) -> Option<Face<'_>> {
        self.face_at(0)
    }

    /// Parses and returns the face at `index`, if present and valid.
    #[must_use]
    pub(crate) fn face_at(&self, index: usize) -> Option<Face<'_>> {
        let bytes = self.faces.get(index)?;
        Face::parse(bytes, 0).ok()
    }
}

/// Extract a human-readable family name matching `target_id` from `face`'s
/// `name` table, preferring English (US) Unicode entries.
fn extract_family_name(face: &Face<'_>, target_id: u16) -> Option<String> {
    let mut fallback_unicode: Option<String> = None;
    let mut fallback_ascii: Option<String> = None;
    for name in face.names() {
        if name.name_id != target_id {
            continue;
        }
        if let Some(decoded) = name.to_string() {
            if decoded.is_empty() {
                continue;
            }
            // Windows English (US) is 0x0409; Unicode platform uses 0.
            if name.language_id == 0x0409 || name.platform_id == PlatformId::Unicode {
                return Some(decoded);
            }
            if fallback_unicode.is_none() {
                fallback_unicode = Some(decoded);
            }
        } else if name.platform_id == PlatformId::Macintosh
            && name.encoding_id == 0
            && !name.name.is_empty()
            && name.name.is_ascii()
            && fallback_ascii.is_none()
        {
            if let Ok(s) = std::str::from_utf8(name.name) {
                fallback_ascii = Some(s.to_owned());
            }
        }
    }
    fallback_unicode.or(fallback_ascii)
}

/// Horizontal kerning adjustment, in font design units, between two adjacent
/// glyphs on a baseline.
///
/// Reads the legacy `kern` table — the same source FreeType consults for its
/// default kerning, which is what matplotlib's Agg text rendering uses. GPOS
/// kerning is intentionally ignored: resolving it correctly needs a shaping
/// engine, and DejaVu Sans (like most core fonts) ships the same pairs in the
/// legacy `kern` table that FreeType reads. Returns `0.0` when the font has no
/// `kern` table or no pair value for `(left, right)`.
///
/// The value is in the same font design units as `glyph_hor_advance`, so callers
/// scale it by `font_size_px / units_per_em` alongside the advance.
#[must_use]
pub(crate) fn horizontal_kerning(face: &Face<'_>, left: GlyphId, right: GlyphId) -> f64 {
    let Some(kern) = face.tables().kern else {
        return 0.0;
    };
    // Sum the horizontal, non-state-machine subtables that cover this pair.
    // DejaVu Sans has a single format-0 horizontal subtable, so this reduces to
    // one lookup in practice, matching FreeType's behavior.
    let mut units: i32 = 0;
    for subtable in kern.subtables {
        if !subtable.horizontal || subtable.variable {
            continue;
        }
        if let Some(value) = subtable.glyphs_kerning(left, right) {
            units += i32::from(value);
        }
    }
    f64::from(units)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The embedded font inflates to exactly matplotlib's DejaVuSans.ttf
    /// (756 072 bytes, SHA-256
    /// 3fdf69cabf06049ea70a00b5919340e2ce1e6d02b0cc3c4b44fb6801bd1e0d22),
    /// pinned here by its FNV-1a hash.
    #[test]
    fn embedded_font_inflates_to_the_vendored_ttf() {
        let ttf = dejavu_sans_ttf();
        assert_eq!(ttf.len(), 756_072);
        let fnv = ttf.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        assert_eq!(fnv, 0xc6bb_b6aa_5af4_6d0b);
    }

    #[test]
    fn default_sources_share_the_inflated_font() {
        let (a, b) = (FontSource::dejavu_sans(), FontSource::dejavu_sans());
        assert!(std::ptr::eq(a.faces[0].as_ref(), b.faces[0].as_ref()));
    }
}
