# Architecture

## Source layout

| File | Responsibility |
| --- | --- |
| `index.js` | Platform detection and native addon loading |
| `src/lib.rs` | Node-API bindings and option validation |
| `src/core.rs` | QR encoding and mask selection |
| `src/render/mod.rs` | Colors, dimensions, and shared logo layout |
| `src/render/svg.rs` | SVG output |
| `src/render/png.rs` | Rasterization, compositing, and PNG output |
| `src/render/rounded.rs` | Module and finder contours and scanline coverage |
| `src/render/caption.rs` | Caption layout, SVG glyph paths and PNG glyph coverage |
| `src/assets.rs` | PNG logo decoding |
| `src/assets/svg.rs` | SVG logo preparation |

## Encoding

Each render call encodes UTF-8 text into a `Symbol`: the module grid, version,
and mask. Both output formats use the same encoder.

The encoder supports QR Model 2 versions 1–40 and all four error-correction
levels. It uses byte mode; numeric and alphanumeric segmentation are not supported.
Version selection chooses the smallest symbol that fits the payload.

Reed-Solomon error correction uses GF(256) with primitive polynomial `0x11D`.
The encoder builds an 8 KiB table of divisor products on first use of each
parity length. It borrows data blocks and interleaves them with the computed
parity bytes before module placement.
A separate function-module map protects finder, timing, alignment, format,
and version patterns.

All eight masks are scored for same-color runs, 2×2 blocks, finder-like patterns,
and dark/light balance. The lowest-penalty mask is applied to the final symbol.

## Rendering

Classic square SVG output combines adjacent dark modules into horizontal path runs.
Dimensions and colors are validated; payload text is not inserted into markup.

The connected styles trace module boundaries. `rounded` softens outer and
inner corners, while `rounded-blocks` rounds only the outer corners.
Diagonal-only contacts stay separate. Dots and rounded squares each occupy
one cell. Bars span a run of dark cells along one axis. These four separated
styles keep the 5×5 alignment markers solid so scanners can locate them.

`finderStyle` selects the ring and center together for all three corner markers.
When pixel rounding would misstate the grid size, the renderer distributes the
rounded widths between opposite finders to preserve the average module pitch.
SVGs with fewer than two pixels per module keep their exact vector geometry so
enlargement preserves the finder positions. SVG fills styled contours with the
even-odd rule. PNG rasterizes curved contours with antialiased scanline coverage
and draws square data modules as integer pixel runs.

PNG output is non-interlaced, 8-bit RGBA with IHDR, IDAT, and IEND chunks.
The renderer streams Sub-filtered rows into one `zlib-rs` RLE stream. It
batches repeated scanlines outside a logo using the Up filter with an all-zero
payload. Logo compositing updates the backing area and the Sub difference
immediately to its right. The compressed data goes into a single IDAT chunk.

Caption layout uses the bundled font for both formats. SVG caches unscaled
path data for the first 512 glyph IDs and applies the current position and scale
when writing each glyph. It writes other outlines directly into the SVG. PNG
uses the same coverage-to-color table for glyphs and antialiased modules.

Both formats composite foreground over background with source-over alpha.
They share pixel-aligned logo placement and a rectangular backing with
square corners. Padding is rounded up to whole output pixels.

## Logos

Assets are parsed once in the renderer constructor and reused.

PNG logos are decoded into RGBA pixels, resized with bilinear interpolation in
premultiplied-alpha space, and composited before PNG compression. The decoder
supports non-interlaced 8-bit RGB/RGBA and RGB `tRNS` transparency. It validates
chunk checksums, ordering, and critical chunk types.

SVG logos retain their viewBox and presentation, with root geometry overridden
to fit the configured bounds. CSS-free shape-based logos stay inline, with sizing
and outlines expressed as presentation attributes for strict CSP hosts. Logos
containing inline CSS, stylesheets, scripts, or foreignObject elements use isolated
SVG data images. These require data-image support in the viewer; some viewers cache them
at their nominal size when zooming.

Inline IDs and local references use content-derived namespaces. Normal and
outline copies have separate namespaces; outline IDs also account for configured
stroke width. XML references and CSS URL escapes are decoded before rewriting.

Outlines are separate stroke-only copies of vector shapes and text.
Clipping, masking, and paint definitions retain their fills. An expanded viewport
allows strokes outside the source viewBox. Inline outlines retain the original
viewport in a symbol, so host `svg { overflow: hidden }` rules cannot crop its
strokes. Root presentation effects apply to a rendered group inside the symbol.
Ordinary inline outlines use logo-unit strokes that scale with the
displayed QR. Internally transformed shapes and nested SVG viewports use an
isolated outline image: non-scaling strokes preserve uniform
thickness inside that document, while the image scales with the QR. These outlines
also require data-image support.

## Input boundaries

SVG input must be trusted and self-contained. The scanner checks tag nesting,
attribute references, and complete inline CSS boundaries; it is not an XML/CSS
validator or sanitizer. DTDs and custom entities are unsupported.

Limits enforced at the native boundary:

- Output: 21–4096 pixels; PNG also needs one pixel per module including margins.
- SVG viewBox: dimensions `1e-9..=1e12`, origin magnitudes at most `1e12`.
- PNG logos: dimensions at most 4096 pixels, compressed IDAT data at most
  16 MiB, inflated scanlines at most 64 MiB.
- Payloads exceeding version 40 capacity return an error.

The synchronous renderer has no filesystem, HTTP, or application-cache behavior.
The JavaScript loader selects a native artifact for a
[supported platform](./NATIVE-BUILDS.md); unsupported platforms fail without a
fallback renderer.

The native library uses `napi` and `napi-derive` for the Node-API bridge,
`zlib-rs` for compression and `ab_glyph` for caption outlines and rasterization.
