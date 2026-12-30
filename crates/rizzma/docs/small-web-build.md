# Small WebAssembly builds

With default features, `rizzma` compiles its 3D module, pyplot facade, JSON
portable codec, `WasmFigure` DOM bridge, and an embedded copy of DejaVu Sans
(~738 KiB uncompressed). For a web app with a tight bundle budget, turning off
default features, letting the page supply a font, and optimizing with
`wasm-opt` shrinks a four-series chart from **753 KiB gzip (593 KiB brotli)**
to **243 KiB gzip (195 KiB brotli)**. That excludes the font file your page
supplies, so the saving is largest when the page already loads a TTF or OTF.

## Why you must drop the `wasm` feature

The largest piece of a default wasm binary is the embedded `DejaVuSans.ttf`
font (~371 KiB gzip on its own). Constructing figures with
`Figure::from_pixels_with_font` or `Figure::new_with_font` avoids referencing
that static so LTO can dead-strip it.

**In 1.x, `WasmFigure` (`features = ["wasm"]`) cannot drop the embedded font.**
Because `WasmFigure::new` and `WasmFigure::from_pixels` are exported via
`#[wasm_bindgen]`, the linker treats them as live roots and keeps
`DejaVuSans.ttf` in `.rodata` even if your code calls `WasmFigure::set_font` or
never constructs a `WasmFigure`. To eliminate the embedded font in 1.x, omit the
`wasm` feature and blit `Figure::to_rgba8()` to a `<canvas>` yourself (~25 lines
of `web-sys` glue below).

## `Cargo.toml`

Disable default features on `rizzma` and configure `[profile.release]` for size:

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
rizzma = { version = "1.15", default-features = false }
wasm-bindgen = "0.2"
web-sys = { version = "0.3", features = [
    "Window",
    "Document",
    "Element",
    "HtmlCanvasElement",
    "CanvasRenderingContext2d",
    "ImageData",
] }

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
```

`strip = true` saves less than 1 KiB more after `wasm-opt`, and makes recent
`wasm-bindgen` versions warn that they cannot detect the enabled wasm features.

## Build and optimize

Build for `wasm32-unknown-unknown`, generate JS bindings with `wasm-bindgen`,
and run Binaryen's `wasm-opt -Oz`:

```sh
cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir pkg \
  target/wasm32-unknown-unknown/release/my_chart.wasm
wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int \
  pkg/my_chart_bg.wasm -o pkg/my_chart_bg.wasm
```

The `--enable-bulk-memory` and `--enable-nontrapping-float-to-int` flags match
the wasm instructions Rust emits by default.

## Minimal `<canvas>` adapter (without the `wasm` feature)

Pass raw TTF or OTF font bytes from JavaScript into `FontSource::from_bytes`,
build the figure with `Figure::from_pixels_with_font`, and push the resulting
straight RGBA8 buffer onto the canvas with `putImageData`:

```rust,ignore
use rizzma::Figure;
use rizzma::core::color::Rgba;
use rizzma::text::FontSource;
use wasm_bindgen::{Clamped, JsCast, prelude::*};

#[wasm_bindgen]
pub fn draw_stacked(
    canvas_id: &str,
    width_px: u32,
    height_px: u32,
    font_bytes: &[u8],
    x: &[f64],
    s0: &[f64],
    s1: &[f64],
    s2: &[f64],
    s3: &[f64],
) -> Result<(), JsValue> {
    let font = FontSource::from_bytes(font_bytes.to_vec())
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mut fig = Figure::from_pixels_with_font(width_px, height_px, font);
    let ax = fig.add_subplot(1, 1, 1);
    let colors = [
        Rgba::new(0.12, 0.47, 0.71, 1.0),
        Rgba::new(1.0, 0.50, 0.05, 1.0),
        Rgba::new(0.17, 0.63, 0.17, 1.0),
        Rgba::new(0.84, 0.15, 0.16, 1.0),
    ];
    ax.stackplot_with_colors(x, &[s0, s1, s2, s3], &colors);
    ax.legend(vec![
        (colors[0], "A".into()),
        (colors[1], "B".into()),
        (colors[2], "C".into()),
        (colors[3], "D".into()),
    ]);

    let (rgba, w, h) = fig.to_rgba8();
    let window = web_sys::window().ok_or("no window")?;
    let doc = window.document().ok_or("no document")?;
    let canvas: web_sys::HtmlCanvasElement = doc
        .get_element_by_id(canvas_id)
        .ok_or("canvas element not found")?
        .dyn_into()?;
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx: web_sys::CanvasRenderingContext2d =
        canvas.get_context("2d")?.ok_or("no 2d context")?.dyn_into()?;
    let img = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        Clamped(&rgba),
        w,
        h,
    )?;
    ctx.put_image_data(&img, 0.0, 0.0)
}
```

On the JavaScript side, fetch the font once and reuse the `Uint8Array` across
redraws:

```js
import init, { draw_stacked } from "./pkg/my_chart.js";

await init();
const fontBytes = new Uint8Array(
  await (await fetch("/fonts/Inter-Regular.ttf")).arrayBuffer(),
);
draw_stacked("chart", 800, 480, fontBytes, x, s0, s1, s2, s3);
```

## Font formats and missing glyphs

- **TTF and OTF only — not WOFF or WOFF2.** Web pages usually serve WOFF2,
  which `rizzma` does not decode. Serve an uncompressed `.ttf` or `.otf` file
  (over HTTP gzip/brotli) or decompress WOFF2 before passing the bytes in.
  WOFF/WOFF2 input returns `Err(FontError::UnsupportedFormat(_))` and never
  panics.
- **Missing glyphs are silently skipped.** If your primary font lacks a
  character (for example, Unicode minus `−`, Greek letters, or math symbols
  used by `$...$` mathtext), register a fallback face with
  `FontSource::try_register_face`:

```rust
use rizzma::Figure;
use rizzma::text::FontSource;

# let primary_ttf: Vec<u8> = rizzma::text::font::DEJAVU_SANS_TTF.to_vec();
# let symbol_fallback_ttf: Vec<u8> = rizzma::text::font::DEJAVU_SANS_TTF.to_vec();
let mut font = FontSource::from_bytes(primary_ttf)?;
font.try_register_face(symbol_fallback_ttf)?;
let fig = Figure::from_pixels_with_font(800, 480, font);
# let _ = fig;
# Ok::<(), rizzma::text::FontError>(())
```

- **Variable fonts:** TrueType variable fonts draw at their default instance;
  CFF2-only variable OpenType fonts are not parsed.

## Measured bundle sizes

Sizes below were measured on the four-series stacked-area chart above using
`wasm32-unknown-unknown`, `wasm-bindgen 0.2.126`, Binaryen `wasm-opt` 123,
`gzip -9`, and `brotli -q 11` (`1 KiB = 1,024 bytes`). A caller-supplied font
is a separate download and is not counted:

| Build configuration | Raw | Gzip | Brotli |
|---|---:|---:|---:|
| Default `[profile.release]`, `features = ["wasm"]`, no `wasm-opt` | 1,857 KiB | 753 KiB | 593 KiB |
| `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `wasm-opt -Oz`, `features = ["wasm"]` | 1,399 KiB | 637 KiB | 513 KiB |
| Same, drop `"wasm"` (`default-features = false`), embedded font (`Figure::from_pixels`) | 1,348 KiB | 614 KiB | 494 KiB |
| Same + caller-supplied font (`Figure::from_pixels_with_font`) | 617 KiB | 243 KiB | 195 KiB |
| Same + `panic = "abort"` + `strip = true` | 616 KiB | 242 KiB | 195 KiB |
| *Comparison:* same profile + caller font, but `features = ["wasm"]` still enabled | 1,397 KiB | 636 KiB | 512 KiB |

Adding `panic = "abort"` and `strip = true` also trims the pre-`wasm-opt`
binary from 784 KiB to 652 KiB raw if you skip `wasm-opt` during local
iteration.

## Rendering SVG instead of `<canvas>`

If your page displays SVG via `fig.to_svg()`, set `RcParams::svg_fonttype` to
`SvgFontType::None` to emit native `<text>` elements instead of per-glyph
`<path>` outlines. When you supply a font with `Figure::from_pixels_with_font`
and leave `RcParams::font_family` at its default, `to_svg()` automatically
writes your supplied font's family name so browser rendering matches layout:

```rust
use rizzma::{Figure, RcParams, core::SvgFontType, text::FontSource};

# let font_bytes: Vec<u8> = rizzma::text::font::DEJAVU_SANS_TTF.to_vec();
let font = FontSource::from_bytes(font_bytes)?;
let rc = RcParams { svg_fonttype: SvgFontType::None, ..RcParams::default() };
let fig = Figure::from_pixels_with_font(800, 480, font).with_rcparams(rc);
let svg = fig.to_svg();
assert!(svg.contains("<svg"));
# Ok::<(), rizzma::text::FontError>(())
```
