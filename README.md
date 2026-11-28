# `@eriksremess/qr`

Fast PNG and SVG QR codes for Node.js, powered by Rust. Supports UTF-8 text,
custom module shapes, finder patterns, transparent colors, and optional logos.

## Install

Requires Node.js 26 or newer on Linux x86-64 with glibc or Apple Silicon macOS.
Native binaries are included; Rust is only needed to build from source.

```sh
npm install @eriksremess/qr --registry=https://npm.pkg.github.com
```

## Usage

```js
import { QrRenderer } from "@eriksremess/qr";

const qr = new QrRenderer({
  foreground: "#172554",
  background: "#eff6ff",
  errorCorrection: "high",
});

const svg = qr.svg("https://example.com", { size: 512 }); // string
const png = qr.png("https://example.com", { size: 1024 }); // Buffer
```

Both methods are synchronous. Create a renderer once per style and reuse it.

### Module shapes and corners

`moduleStyle` controls the small shapes in the code. `finderStyle` controls the
three large corner markers. All combinations work in SVG and PNG, with or
without a logo.

| `moduleStyle` | Appearance |
| --- | --- |
| `"square"` | Classic edge-to-edge squares |
| `"rounded-squares"` | Separate small squares with rounded corners |
| `"dots"` | Separate circular dots |
| `"horizontal-bars"` | Adjacent dark modules join across each row, with round ends |
| `"vertical-bars"` | Adjacent dark modules join down each column, with round ends |
| `"rounded-blocks"` | Joined blocks with round outer corners and square inside corners |
| `"rounded"` | Connected shapes with gently rounded outer and inside corners |

Choose `finderStyle: "square"` for square rings and centers, `"rounded"` for
rounded rings with circular centers, or `"soft"` for gently rounded centers.
For example, `new QrRenderer({ moduleStyle: "dots", finderStyle: "rounded" })`
renders dots with rounded corner markers. Add `logoSvg` and/or `logoPng` to
brand the same design.

Use 512px or larger for dense styled symbols and check the final scan result.

## Options

Pass styling options to `new QrRenderer(options)`:

| Option | Default | Values |
| --- | --- | --- |
| `errorCorrection` | `"medium"` | `"low"`, `"medium"`, `"quartile"`, `"high"` |
| `moduleStyle` | `"square"` | See [module shapes](#module-shapes-and-corners) |
| `finderStyle` | `"soft"` for `moduleStyle: "rounded"`, otherwise `"square"` | `"square"`, `"rounded"`, `"soft"` |
| `foreground` | `"#000000"` | Hex color |
| `background` | `"#ffffff"` | Hex color |
| `margin` | `4` | Integer, 0–32 modules |
| `logoSvg` | none | SVG string, for SVG output |
| `logoPng` | none | PNG `Buffer`, for PNG output |
| `logoScale` | `1 / 3` | Maximum logo dimension relative to output size, 0.05–0.5 |
| `logoPadding` | `0.35` | Backing padding, 0–4 modules, rounded up to pixels |
| `logoBackground` | QR background | Hex color |
| `svgLogoOutlineColor` | none | Hex color, SVG only |
| `svgLogoOutlineWidth` | `0` | 0–128 logo viewBox units, SVG only |

Colors accept `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA`; the `#` is optional.
Alpha is supported in both formats.

Pass `{ size }` to `.svg()` or `.png()` for a square image, defaulting to 512
pixels. Size must be an integer from 21 to 4096. PNG also requires at least one
pixel per QR module, including the margin. Invalid options and oversized payloads
throw errors.

Output options accept `captionLines` for up to two lines of 256 characters each.
Captions add space below the square QR symbol. Both formats use the bundled
M PLUS 1p Bold glyphs and require no installed fonts. The gap below the last QR
modules matches the space below the caption, including the symbol’s quiet zone
in the upper gap. For example,
`qr.png(url, { size: 1024, captionLines: ["Lunch menu", "example.org/menu"] })`.
The font covers Latin and Japanese text. See [its license](./fonts/OFL.txt).

For a two-color PNG logo, `pngLogoPalette` accepts opaque `sourceForeground`,
`sourceBackground`, `foreground` and `background` colors. It only recolors the
embedded bitmap. SVG artwork accepts colors in its own paint attributes.

## Logos

Supply each format separately; SVG logos are not converted to PNG automatically.

For strict CSP pages, use SVG presentation attributes rather than `style` or
stylesheets. CSS-based logos and outlines with internal transforms or nested SVG
viewports use isolated data images, which require `img-src data:`.

```js
import { readFileSync } from "node:fs";
import { QrRenderer } from "@eriksremess/qr";

const branded = new QrRenderer({
  errorCorrection: "high",
  logoSvg: readFileSync("logo.svg", "utf8"),
  logoPng: readFileSync("logo.png"),
  logoScale: 0.2,
  logoBackground: "#ffffff00",
  logoPadding: 0,
});
```

- SVG: trusted, self-contained markup with a numeric `viewBox`. No external
  assets or DTDs; incomplete inline CSS is rejected. This is not a sanitizer.
- PNG: non-interlaced, 8-bit RGB or RGBA. RGB `tRNS` transparency is supported.
- SVG logos containing stylesheets use embedded data images. Allow these in your
  Content Security Policy and generate at the intended display/export size.

Keep logos small and test the final QR code with a scanner; error correction
does not guarantee readability after covering modules.

For source builds, tests, examples, and benchmarks, see [development.md](./development.md).
