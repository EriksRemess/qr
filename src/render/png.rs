use super::{
    LogoLayout, ModuleStyle, RenderError, Style, is_dark_at,
    rounded::{FinderLayout, ModuleGeometry, finder_cell},
    symbol_coordinate, validate_size,
};
use crate::assets::PngLogo;
use crate::core::Symbol;
use zlib_rs::{Deflate, DeflateConfig, DeflateFlush, Status, Strategy, crc32::crc32};

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Render an 8-bit RGBA, non-interlaced PNG.
///
/// Sub filtering leaves nonzero bytes at color transitions. Identical rows
/// use the Up filter so that their entire payload is zero for RLE compression.
pub fn render_png(
    symbol: &Symbol,
    style: &Style,
    size: u32,
    logo: Option<&PngLogo>,
) -> Result<Vec<u8>, RenderError> {
    render_png_with_caption(symbol, style, size, logo, None)
}

pub(crate) fn render_png_with_caption(
    symbol: &Symbol,
    style: &Style,
    size: u32,
    logo: Option<&PngLogo>,
    caption: Option<&super::caption::Caption>,
) -> Result<Vec<u8>, RenderError> {
    let size = validate_size(size)?;
    let height = size + caption.map_or(0, |caption| caption.height);
    let total_modules = symbol.size + style.margin as usize * 2;
    if size < total_modules {
        return Err(RenderError::OutputTooSmall {
            size,
            minimum: total_modules,
        });
    }
    let mut image = ImageData::new();
    let mut row = vec![0_u8; size * 4 + 1];
    // Batch consecutive Up rows so long runs need fewer deflate calls.
    let mut up = vec![0_u8; (32 * 1024).max(row.len())];
    let mut pending = 0;
    let logo = logo.map(|logo| LogoPlacement::new(logo, style, size, total_modules));
    let ink = Pixel::from_color(style.foreground);
    // Keep hidden RGB the same as the ink so straight-RGBA resizing cannot mix in a matte.
    let background = if style.background.alpha == 0 {
        Pixel { alpha: 0, ..ink }
    } else {
        Pixel::from_color(style.background)
    };
    let foreground = ink.over(background);
    let finders = FinderLayout::new(symbol.size, style.margin as usize, size);
    let colors = ink.coverage_colors(background);
    let mut styled = (!style.is_plain_square() || finders.adjusted).then(|| {
        let raster = ModuleGeometry::new(symbol, style, &finders).raster(size, total_modules);
        (raster, vec![0_u8; size], vec![0_u8; size])
    });
    // Square data stays on integer pixel runs even when the finders need antialiasing.
    let square_edges = (styled.is_some() && style.module_style == ModuleStyle::Square).then(|| {
        (0..=symbol.size)
            .map(|x| ((style.margin as usize + x) * size).div_ceil(total_modules))
            .collect::<Vec<_>>()
    });
    let mut previous_without_logo = false;
    let mut previous_module_y = 0;

    for y in 0..size {
        let module_y = symbol_coordinate(y, size, total_modules);
        let row_logo = logo
            .as_ref()
            .filter(|placement| (placement.backing_y..placement.backing_bottom).contains(&y));
        let (styled_row, repeated) = if let Some((raster, coverage, previous)) = &mut styled {
            let repeated = if (square_edges.is_none() || module_y == previous_module_y)
                && raster.repeats_previous_row(y)
            {
                true
            } else {
                std::mem::swap(coverage, previous);
                raster.row(y, coverage);
                if let Some(edges) = &square_edges
                    && let Some(data_y) = module_y.checked_sub(style.margin as usize)
                    && data_y < symbol.size
                {
                    for (x, &[start, end]) in edges.array_windows::<2>().enumerate() {
                        if symbol.module(x, data_y) && !finder_cell(x, data_y, symbol.size) {
                            coverage[start..end].fill(255);
                        }
                    }
                }
                coverage == previous
            };
            (Some(&coverage[..]), repeated)
        } else {
            (None, previous_module_y == module_y)
        };
        let copy_previous = repeated && previous_without_logo && row_logo.is_none();
        previous_without_logo = row_logo.is_none();
        previous_module_y = module_y;
        if copy_previous {
            up[pending] = 2;
            pending += row.len();
        }
        if pending > 0 && (!copy_previous || pending + row.len() > up.len() || y + 1 == size) {
            image.write(&up[..pending], DeflateFlush::NoFlush)?;
            pending = 0;
        }
        if copy_previous {
            continue;
        }

        row.fill(0);
        row[0] = 1;
        let samples = row[1..].as_chunks_mut::<4>().0;
        let mut left = [0_u8; 4];
        let square_color = |module_x| {
            if is_dark_at(symbol, style, module_x, module_y) {
                foreground
            } else {
                background
            }
        };
        if let Some(coverage) = styled_row {
            let mut last_coverage = None;
            for (sample, &value) in samples.iter_mut().zip(coverage) {
                if last_coverage != Some(value) {
                    colors[value as usize].write_sub(sample, &mut left);
                    last_coverage = Some(value);
                }
            }
        } else {
            for module_x in 0..total_modules {
                let pixel = square_color(module_x);
                if pixel.channels() != left {
                    let x = (module_x * size).div_ceil(total_modules);
                    pixel.write_sub(&mut samples[x], &mut left);
                }
            }
        }
        if let Some(logo) = row_logo {
            logo.composite_row(samples, y, |x| match styled_row {
                Some(coverage) => colors[coverage[x] as usize],
                None => square_color(symbol_coordinate(x, size, total_modules)),
            });
        }
        image.write(&row, DeflateFlush::NoFlush)?;
    }

    if let Some(caption) = caption {
        let mask = caption.coverage(size);
        row[0] = 1;
        for alphas in mask.chunks_exact(size) {
            let mut left = [0; 4];
            for (sample, &alpha) in row[1..].as_chunks_mut::<4>().0.iter_mut().zip(alphas) {
                colors[alpha as usize].write_sub(sample, &mut left);
            }
            image.write(&row, DeflateFlush::NoFlush)?;
        }
    }
    let compressed = image.finish()?;
    let mut output = Vec::with_capacity(compressed.len() + 80);
    output.extend_from_slice(SIGNATURE);
    let mut header = [0_u8; 13];
    header[0..4].copy_from_slice(&(size as u32).to_be_bytes());
    header[4..8].copy_from_slice(&(height as u32).to_be_bytes());
    header[8] = 8; // Bit depth.
    header[9] = 6; // RGBA.
    pack_chunk(&mut output, b"IHDR", &header);
    pack_chunk(&mut output, b"IDAT", &compressed);
    pack_chunk(&mut output, b"IEND", &[]);
    Ok(output)
}

// Keep one zlib stream across all rows, including the caption. The compressed
// buffer grows only when the encoder fills it, independently of the raw size.
struct ImageData {
    stream: Deflate,
    bytes: Vec<u8>,
}

impl ImageData {
    fn new() -> Self {
        let mut config = DeflateConfig::best_speed();
        config.strategy = Strategy::Rle;
        Self {
            stream: Deflate::new_with_config(config),
            bytes: vec![0; 16 * 1024],
        }
    }

    fn write(&mut self, mut input: &[u8], flush: DeflateFlush) -> Result<(), RenderError> {
        loop {
            let start = self.stream.total_out() as usize;
            if start == self.bytes.len() {
                self.bytes.resize(start * 2, 0);
            }
            let before = self.stream.total_in();
            let status = self
                .stream
                .compress(input, &mut self.bytes[start..], flush)
                .map_err(|_| RenderError::Compression)?;
            let consumed = (self.stream.total_in() - before) as usize;
            input = &input[consumed..];
            if input.is_empty() && (flush == DeflateFlush::NoFlush || status == Status::StreamEnd) {
                return Ok(());
            }
            if consumed == 0 && self.stream.total_out() as usize == start {
                return Err(RenderError::Compression);
            }
        }
    }

    fn finish(mut self) -> Result<Vec<u8>, RenderError> {
        self.write(&[], DeflateFlush::Finish)?;
        self.bytes.truncate(self.stream.total_out() as usize);
        Ok(self.bytes)
    }
}

#[derive(Clone, Copy)]
struct Pixel {
    red: u8,
    green: u8,
    blue: u8,
    alpha: u8,
}

impl Pixel {
    fn coverage_colors(self, background: Self) -> [Self; 256] {
        std::array::from_fn(|coverage| {
            let alpha = ((u16::from(self.alpha) * coverage as u16 + 127) / 255) as u8;
            Self { alpha, ..self }.over(background)
        })
    }

    fn channels(self) -> [u8; 4] {
        [self.red, self.green, self.blue, self.alpha]
    }

    fn write_sub(self, destination: &mut [u8; 4], left: &mut [u8; 4]) {
        let rgba = self.channels();
        for i in 0..4 {
            destination[i] = rgba[i].wrapping_sub(left[i]);
        }
        *left = rgba;
    }

    fn from_color(color: super::Color) -> Self {
        Self {
            red: color.red,
            green: color.green,
            blue: color.blue,
            alpha: color.alpha,
        }
    }

    /// Composite this straight-alpha foreground over another straight-alpha
    /// pixel. Integer math keeps PNG and SVG transparency semantics aligned
    /// without a floating-point operation for every output pixel.
    fn over(self, background: Self) -> Self {
        if self.alpha == 0 {
            return background;
        }
        if self.alpha == 255 {
            return self;
        }

        let source_alpha = u32::from(self.alpha);
        let background_alpha = u32::from(background.alpha);
        let inverse = 255 - source_alpha;
        let alpha_numerator = source_alpha * 255 + background_alpha * inverse;
        if alpha_numerator == 0 {
            return Self {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            };
        }
        let blend = |foreground: u8, backdrop: u8| {
            let numerator = u32::from(foreground) * source_alpha * 255
                + u32::from(backdrop) * background_alpha * inverse;
            ((numerator + alpha_numerator / 2) / alpha_numerator) as u8
        };
        Self {
            red: blend(self.red, background.red),
            green: blend(self.green, background.green),
            blue: blend(self.blue, background.blue),
            alpha: ((alpha_numerator + 127) / 255) as u8,
        }
    }
}

struct LogoPlacement<'a> {
    logo: &'a PngLogo,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    backing_x: usize,
    backing_y: usize,
    backing_right: usize,
    backing_bottom: usize,
    background: Pixel,
    x_samples: Vec<AxisSample>,
    y_samples: Vec<AxisSample>,
}

#[derive(Clone, Copy)]
struct AxisSample {
    lower: usize,
    upper: usize,
    upper_weight: u16,
}

impl<'a> LogoPlacement<'a> {
    fn new(logo: &'a PngLogo, style: &Style, size: usize, total_modules: usize) -> Self {
        let layout = LogoLayout::new(
            logo.width as f64,
            logo.height as f64,
            style,
            size,
            total_modules,
        );
        let (x, y, width, height) = (layout.x, layout.y, layout.width, layout.height);
        Self {
            logo,
            x,
            y,
            width,
            height,
            backing_x: layout.left,
            backing_y: layout.top,
            backing_right: layout.right,
            backing_bottom: layout.bottom,
            background: Pixel::from_color(style.logo_background),
            x_samples: sampling_axis(logo.width, width),
            y_samples: sampling_axis(logo.height, height),
        }
    }

    fn composite_row(&self, samples: &mut [[u8; 4]], y: usize, base: impl Fn(usize) -> Pixel) {
        let mut left = if self.backing_x == 0 {
            [0; 4]
        } else {
            base(self.backing_x - 1).channels()
        };
        let within_logo = (self.y..self.y + self.height).contains(&y);
        for (offset, sample) in samples[self.backing_x..self.backing_right]
            .iter_mut()
            .enumerate()
        {
            let x = self.backing_x + offset;
            let mut pixel = if self.background.alpha == 255 {
                self.background
            } else {
                self.background.over(base(x))
            };
            if within_logo && (self.x..self.x + self.width).contains(&x) {
                pixel = self.sample(x - self.x, y - self.y).over(pixel);
            }
            pixel.write_sub(sample, &mut left);
        }
        // The first pixel after the backing has a different left neighbor.
        if let Some(next) = samples.get_mut(self.backing_right) {
            base(self.backing_right).write_sub(next, &mut left);
        }
    }

    /// Bilinear filtering avoids magnifying source pixels and keeps raster
    /// logos visually aligned with their vector equivalents. Interpolation is
    /// performed in premultiplied-alpha space so transparent edge pixels do
    /// not introduce dark or colored fringes.
    fn sample(&self, x: usize, y: usize) -> Pixel {
        let horizontal = self.x_samples[x];
        let vertical = self.y_samples[y];
        // Weights sum to 65536. Even (255 * 255 + 255 / 2) * 65536 fits u32.
        let weights = [
            u32::from(256 - horizontal.upper_weight) * u32::from(256 - vertical.upper_weight),
            u32::from(horizontal.upper_weight) * u32::from(256 - vertical.upper_weight),
            u32::from(256 - horizontal.upper_weight) * u32::from(vertical.upper_weight),
            u32::from(horizontal.upper_weight) * u32::from(vertical.upper_weight),
        ];
        let offsets = [
            (vertical.lower * self.logo.width + horizontal.lower) * 4,
            (vertical.lower * self.logo.width + horizontal.upper) * 4,
            (vertical.upper * self.logo.width + horizontal.lower) * 4,
            (vertical.upper * self.logo.width + horizontal.upper) * 4,
        ];
        let mut alpha_sum = 0_u32;
        let mut premultiplied = [0_u32; 3];
        for (weight, offset) in weights.into_iter().zip(offsets) {
            let alpha = u32::from(self.logo.rgba[offset + 3]);
            alpha_sum += weight * alpha;
            for (channel, sum) in premultiplied.iter_mut().enumerate() {
                *sum += weight * alpha * u32::from(self.logo.rgba[offset + channel]);
            }
        }
        if alpha_sum == 0 {
            return Pixel {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            };
        }
        Pixel {
            red: ((premultiplied[0] + alpha_sum / 2) / alpha_sum) as u8,
            green: ((premultiplied[1] + alpha_sum / 2) / alpha_sum) as u8,
            blue: ((premultiplied[2] + alpha_sum / 2) / alpha_sum) as u8,
            alpha: ((alpha_sum + 32_768) / 65_536) as u8,
        }
    }
}

fn sampling_axis(source_length: usize, target_length: usize) -> Vec<AxisSample> {
    Vec::from_fn(target_length, |target| {
        let position = ((target as f64 + 0.5) * source_length as f64 / target_length as f64 - 0.5)
            .clamp(0.0, (source_length - 1) as f64);
        let lower = position.floor() as usize;
        let upper = (lower + 1).min(source_length - 1);
        AxisSample {
            lower,
            upper,
            upper_weight: ((position - lower as f64) * 256.0).round() as u16,
        }
    })
}

fn pack_chunk(output: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let checksum_start = output.len();
    output.extend_from_slice(chunk_type);
    output.extend_from_slice(data);
    let checksum = crc32(0, &output[checksum_start..]);
    output.extend_from_slice(&checksum.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EcLevel, encode_text};
    use zlib_rs::{InflateConfig, ReturnCode, decompress_slice};

    #[test]
    fn streamed_rows_survive_output_buffer_growth() {
        let input: Vec<u8> = (0..100_000).map(|i| (i % 251) as u8).collect();
        let mut image = ImageData::new();
        for row in input.chunks(4097) {
            image.write(row, DeflateFlush::NoFlush).unwrap();
        }
        let compressed = image.finish().unwrap();
        let mut output = vec![0; input.len()];
        let (bytes, status) = decompress_slice(&mut output, &compressed, InflateConfig::default());
        assert_eq!(status, ReturnCode::Ok);
        assert_eq!(bytes, input);
    }

    #[test]
    fn emits_png_signature_and_required_chunks() {
        let symbol = encode_text("https://example.com/test", EcLevel::High).unwrap();
        let png = render_png(&symbol, &Style::default(), 256, None).unwrap();
        assert_eq!(&png[..8], SIGNATURE);
        assert!(png.windows(4).any(|window| window == b"IHDR"));
        assert!(png.windows(4).any(|window| window == b"IDAT"));
        assert_eq!(&png[png.len() - 12..png.len() - 8], &[0, 0, 0, 0]);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn straight_alpha_compositing_preserves_transparency() {
        let transparent = Pixel {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        };
        let half_red = Pixel {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 128,
        };
        let result = half_red.over(transparent);
        assert_eq!(
            [result.red, result.green, result.blue, result.alpha],
            [255, 0, 0, 128]
        );

        let blue = Pixel {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 255,
        };
        let result = half_red.over(blue);
        assert_eq!(
            [result.red, result.green, result.blue, result.alpha],
            [128, 0, 127, 255]
        );
    }

    #[test]
    fn logo_resampling_uses_premultiplied_alpha() {
        let logo = PngLogo {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 0],
        };
        let placement = LogoPlacement {
            logo: &logo,
            x: 0,
            y: 0,
            width: 3,
            height: 1,
            backing_x: 0,
            backing_y: 0,
            backing_right: 3,
            backing_bottom: 1,
            background: Pixel {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            x_samples: sampling_axis(2, 3),
            y_samples: sampling_axis(1, 1),
        };

        let midpoint = placement.sample(1, 0);
        assert_eq!(
            [midpoint.red, midpoint.green, midpoint.blue, midpoint.alpha],
            [255, 0, 0, 128]
        );
    }
}
