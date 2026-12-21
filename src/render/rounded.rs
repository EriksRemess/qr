//! Shared module and finder contours for styled SVG and PNG output. Each dark region
//! is painted once, including its holes, so translucent modules have no seams.

use super::{FinderStyle, ModuleStyle, Style};
use crate::core::{Symbol, for_each_alignment};
use std::collections::BTreeMap;
use std::fmt::Write;

const MODULE_RADIUS: f64 = 0.2;
const RASTER_SAMPLES: usize = 8;

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy)]
enum Segment {
    Line(Point),
    Arc {
        end: Point,
        center: Point,
        clockwise: bool,
    },
}

struct Contour {
    radius: f64,
    start: Point,
    segments: Vec<Segment>,
}

pub(super) struct ModuleGeometry {
    contours: Vec<Contour>,
}

impl ModuleGeometry {
    pub fn new(symbol: &Symbol, style: &Style, finders: &FinderLayout) -> Self {
        let mut contours = module_contours(symbol, style);
        finders.append_contours(&mut contours, style.finder_style());
        Self { contours }
    }

    pub fn svg_path(&self) -> String {
        let segments: usize = self.contours.iter().map(|c| c.segments.len()).sum();
        let mut output = String::with_capacity(segments * 18);
        let mut last_radius = None;
        let mut arc = String::new();
        for contour in &self.contours {
            let radius = contour.radius;
            if last_radius != Some(radius) {
                arc.clear();
                write!(arc, "A{radius} {radius} 0 0 ").unwrap();
                last_radius = Some(radius);
            }
            output.push('M');
            write_point(&mut output, contour.start);
            for segment in &contour.segments {
                match segment {
                    Segment::Line(end) => {
                        output.push('L');
                        write_point(&mut output, *end);
                    }
                    Segment::Arc { end, clockwise, .. } => {
                        output.push_str(&arc);
                        output.push_str(if *clockwise { "1 " } else { "0 " });
                        write_point(&mut output, *end);
                    }
                }
            }
            output.push('Z');
        }
        output
    }

    pub fn raster(&self, size: usize, extent: usize) -> ModuleRaster {
        let scale = size as f64 / extent as f64;
        let mut edges = Vec::new();
        let mut rows = vec![Vec::new(); size];
        let mut kernels = Vec::new();
        let mut kernel_ids = BTreeMap::new();
        for contour in &self.contours {
            let mut start = contour.start;
            for segment in &contour.segments {
                let end = match segment {
                    Segment::Line(end) | Segment::Arc { end, .. } => *end,
                };
                if start.y != end.y {
                    let edge = RasterEdge {
                        minimum: start.y.min(end.y) * scale,
                        maximum: start.y.max(end.y) * scale,
                        curve: match segment {
                            Segment::Line(_) => Curve::Vertical(start.x * scale),
                            Segment::Arc { center, .. } => {
                                let radius = contour.radius;
                                let key = (center.y.to_bits(), radius.to_bits());
                                let kernel = *kernel_ids.entry(key).or_insert_with(|| {
                                    let index = kernels.len();
                                    kernels.push(CircleKernel {
                                        y: center.y * scale,
                                        radius: radius * scale,
                                    });
                                    index
                                });
                                Curve::Circle {
                                    x: center.x * scale,
                                    kernel,
                                    sign: if start.x + end.x > 2.0 * center.x {
                                        1.0
                                    } else {
                                        -1.0
                                    },
                                }
                            }
                        },
                    };
                    let index = edges.len();
                    for row in rows
                        .iter_mut()
                        .take((edge.maximum.ceil() as usize).min(size))
                        .skip(edge.minimum.floor() as usize)
                    {
                        row.push(index);
                    }
                    edges.push(edge);
                }
                start = end;
            }
        }
        let mut row_kernels = Vec::with_capacity(size);
        let mut positions = vec![0.0; edges.len()];
        for (y, row) in rows.iter_mut().enumerate() {
            for &index in row.iter() {
                let edge = &edges[index];
                let height = (y as f64 + 0.5).clamp(edge.minimum, edge.maximum);
                positions[index] = edge.x_at(height, &kernels);
            }
            row.sort_unstable_by(|a, b| positions[*a].total_cmp(&positions[*b]));
            let mut ids = row
                .iter()
                .filter_map(|index| match edges[*index].curve {
                    Curve::Circle { kernel, .. } => Some(kernel),
                    _ => None,
                })
                .collect::<Vec<_>>();
            ids.sort_unstable();
            ids.dedup();
            row_kernels.push(ids);
        }
        ModuleRaster {
            edges,
            rows,
            roots: vec![0.0; kernels.len()],
            kernels,
            row_kernels,
            intersections: Vec::new(),
            boundary: vec![0.0; size],
            delta: vec![0; size + 1],
        }
    }
}

// Data contours use hundredth-module coordinates; pixel-aligned finders may
// need more precision. Six decimal places avoid floating-point tails while
// retaining subpixel accuracy even at the largest supported output size.
fn write_point(output: &mut String, point: Point) {
    for (index, value) in [point.x, point.y].into_iter().enumerate() {
        if index != 0 {
            output.push(' ');
        }
        let units = (value * 1_000_000.0).round() as usize;
        super::svg::push_integer(output, units / 1_000_000);
        let mut fraction = units % 1_000_000;
        if fraction == 0 {
            continue;
        }
        output.push('.');
        let mut place = 100_000;
        while fraction != 0 {
            output.push(char::from(b'0' + (fraction / place) as u8));
            fraction %= place;
            place /= 10;
        }
    }
}

pub(super) struct FinderLayout {
    near: [f64; 8],
    far: [f64; 8],
    pub adjusted: bool,
}

impl FinderLayout {
    pub fn new(modules: usize, margin: usize, pixels: usize) -> Self {
        let distance = modules - 7;
        let extent = modules + margin * 2;
        debug_assert!(pixels >= extent);
        let far = margin + distance;
        let scale = pixels as f64 / extent as f64;
        // Scanners estimate the grid from the distance between finder centers
        // divided by the average pitch across their seven-module rings. A
        // pixel of rounding in the rings can shift a dense grid by a version.
        let wrong_pitch = |bias: usize| {
            let snap = |n: usize| (n * pixels + bias) / extent;
            let span = snap(margin + 7) - snap(margin) + snap(far + 7) - snap(far);
            let centers = snap(far + 2) + snap(far + 5) - snap(margin + 2) - snap(margin + 5);
            (centers * 7).abs_diff(distance * span) > span
        };
        // PNG uses ceiling boundaries. Crisp-edged SVG viewers can round to nearest.
        let adjusted = wrong_pitch(extent - 1) || wrong_pitch(extent / 2);
        let axis = |origin: usize, width: usize| {
            if adjusted {
                let start = ((origin as f64 + 3.5) * scale - width as f64 / 2.0)
                    .round()
                    .clamp(0.0, (pixels - width) as f64) as usize;
                std::array::from_fn(|i| (start + (i * width + 3) / 7) as f64 / scale)
            } else {
                std::array::from_fn(|i| ((origin + i) * pixels).div_ceil(extent) as f64 / scale)
            }
        };
        // Split the nearest combined width between the near and far rings.
        // This preserves their mean to half-pixel precision in either axis.
        let near_width = (7 * pixels + extent / 2) / extent;
        let sum = (14 * pixels + extent / 2) / extent;
        Self {
            near: axis(margin, near_width),
            far: axis(far, sum - near_width),
            adjusted,
        }
    }

    fn append_contours(&self, contours: &mut Vec<Contour>, style: FinderStyle) {
        let radii: [f64; 3] = match style {
            FinderStyle::Square => [0.0, 0.0, 0.0],
            FinderStyle::Soft => [1.5, 1.0, 0.65],
            FinderStyle::Rounded => [2.75, 2.2, 1.5],
        };
        contours.reserve(9);
        for (x, y) in [
            (&self.near, &self.near),
            (&self.far, &self.near),
            (&self.near, &self.far),
        ] {
            for (inset, radius) in radii.into_iter().enumerate() {
                let (left, right) = (x[inset], x[7 - inset]);
                let (top, bottom) = (y[inset], y[7 - inset]);
                contours.push(rectangle(
                    left,
                    top,
                    right,
                    bottom,
                    radius.min((right - left).min(bottom - top) / 2.0),
                ));
            }
        }
    }
}

fn module_contours(symbol: &Symbol, style: &Style) -> Vec<Contour> {
    let margin = style.margin as usize;
    let module_style = style.module_style;
    let (end_inset, side_inset, radius) = match module_style {
        ModuleStyle::Rounded => return connected_contours(symbol, margin, MODULE_RADIUS, true),
        ModuleStyle::RoundedBlocks => return connected_contours(symbol, margin, 0.5, false),
        ModuleStyle::Dots => (0.03, 0.03, 0.47),
        ModuleStyle::RoundedSquares => (0.05, 0.05, 0.24),
        ModuleStyle::HorizontalBars | ModuleStyle::VerticalBars => (0.05, 0.15, 0.35),
        ModuleStyle::Square => return Vec::new(),
    };
    let vertical = module_style == ModuleStyle::VerticalBars;
    let single = matches!(
        module_style,
        ModuleStyle::Dots | ModuleStyle::RoundedSquares
    );
    let coord = |n| (margin + n) as f64;
    let mut contours = Vec::new();
    let mut modules = symbol.modules.clone();
    // Gaps through an alignment ring can make a scanner select a nearby data
    // module as the perspective anchor. Draw the complete 5x5 marker once.
    for_each_alignment(symbol.version, |x, y| {
        for row in y - 2..=y + 2 {
            modules[row * symbol.size + x - 2..=row * symbol.size + x + 2].fill(false);
        }
        for inset in 0..3 {
            contours.push(rectangle(
                (margin + x - 2 + inset) as f64,
                (margin + y - 2 + inset) as f64,
                (margin + x + 3 - inset) as f64,
                (margin + y + 3 - inset) as f64,
                0.0,
            ));
        }
    });
    for line in 0..symbol.size {
        let dark = |i| {
            let (x, y) = if vertical { (line, i) } else { (i, line) };
            !finder_cell(x, y, symbol.size) && modules[y * symbol.size + x]
        };
        let mut i = 0;
        while i < symbol.size {
            let start = i;
            i += 1;
            if !dark(start) {
                continue;
            }
            while !single && i < symbol.size && dark(i) {
                i += 1;
            }
            let along = (coord(start) + end_inset, coord(i) - end_inset);
            let across = (coord(line) + side_inset, coord(line + 1) - side_inset);
            let ((left, right), (top, bottom)) = if vertical {
                (across, along)
            } else {
                (along, across)
            };
            contours.push(rectangle(left, top, right, bottom, radius));
        }
    }
    contours
}

pub(super) fn finder_cell(x: usize, y: usize, size: usize) -> bool {
    (y < 7 && (x < 7 || x >= size - 7)) || (x < 7 && y >= size - 7)
}

fn connected_contours(
    symbol: &Symbol,
    margin: usize,
    radius: f64,
    round_concave: bool,
) -> Vec<Contour> {
    let size = symbol.size;
    let stride = size + 1;
    // Directions E/S/W/N. Exposed module edges run with dark on the right.
    let mut edges = vec![0_u8; stride * stride];
    let dark = |x: isize, y: isize| {
        x >= 0
            && y >= 0
            && x < size as isize
            && y < size as isize
            && !finder_cell(x as usize, y as usize, size)
            && symbol.module(x as usize, y as usize)
    };
    for y in 0..size {
        for x in 0..size {
            if !dark(x as isize, y as isize) {
                continue;
            }
            if !dark(x as isize, y as isize - 1) {
                edges[y * stride + x] |= 1;
            }
            if !dark(x as isize + 1, y as isize) {
                edges[y * stride + x + 1] |= 2;
            }
            if !dark(x as isize, y as isize + 1) {
                edges[(y + 1) * stride + x + 1] |= 4;
            }
            if !dark(x as isize - 1, y as isize) {
                edges[(y + 1) * stride + x] |= 8;
            }
        }
    }
    let mut contours = Vec::new();
    for start in 0..edges.len() {
        while edges[start] != 0 {
            let initial = edges[start].trailing_zeros() as usize;
            let mut direction = initial;
            let mut vertex = start;
            let mut vertices = Vec::new();
            loop {
                vertices.push(Point {
                    x: (vertex % stride + margin) as f64,
                    y: (vertex / stride + margin) as f64,
                });
                edges[vertex] &= !(1 << direction);
                vertex = match direction {
                    0 => vertex + 1,
                    1 => vertex + stride,
                    2 => vertex - 1,
                    _ => vertex - stride,
                };
                // A right turn separates cells touching only diagonally.
                let available = edges[vertex] | if vertex == start { 1 << initial } else { 0 };
                let next = [
                    (direction + 1) % 4,
                    direction,
                    (direction + 3) % 4,
                    (direction + 2) % 4,
                ]
                .into_iter()
                .find(|next| available & (1 << next) != 0);
                if vertex == start && next == Some(initial) {
                    break;
                }
                direction = next.expect("closed module boundary");
            }
            let corners = (0..vertices.len())
                .filter_map(|i| {
                    let before = vertices[(i + vertices.len() - 1) % vertices.len()];
                    let point = vertices[i];
                    let after = vertices[(i + 1) % vertices.len()];
                    ((point.x - before.x) * (after.y - point.y)
                        != (point.y - before.y) * (after.x - point.x))
                        .then_some(point)
                })
                .collect::<Vec<_>>();
            contours.push(rounded_contour(&corners, radius, round_concave));
        }
    }
    contours
}

fn rectangle(left: f64, top: f64, right: f64, bottom: f64, radius: f64) -> Contour {
    rounded_contour(
        &[
            Point { x: left, y: top },
            Point { x: right, y: top },
            Point {
                x: right,
                y: bottom,
            },
            Point { x: left, y: bottom },
        ],
        radius,
        true,
    )
}

fn rounded_contour(corners: &[Point], radius: f64, round_concave: bool) -> Contour {
    let mut segments = Vec::with_capacity(corners.len() * 2);
    let mut first = None;
    for i in 0..corners.len() {
        let before = corners[(i + corners.len() - 1) % corners.len()];
        let point = corners[i];
        let after = corners[(i + 1) % corners.len()];
        let direction = |delta: f64| if delta == 0.0 { 0.0 } else { delta.signum() };
        let incoming = Point {
            x: direction(point.x - before.x),
            y: direction(point.y - before.y),
        };
        let outgoing = Point {
            x: direction(after.x - point.x),
            y: direction(after.y - point.y),
        };
        let clockwise = incoming.x * outgoing.y - incoming.y * outgoing.x > 0.0;
        let bend = if clockwise || round_concave {
            radius
        } else {
            0.0
        };
        let entry = Point {
            x: point.x - incoming.x * bend,
            y: point.y - incoming.y * bend,
        };
        let exit = Point {
            x: point.x + outgoing.x * bend,
            y: point.y + outgoing.y * bend,
        };
        if first.is_none() {
            first = Some(entry);
        } else {
            segments.push(Segment::Line(entry));
        }
        if bend == 0.0 {
            continue;
        }
        segments.push(Segment::Arc {
            end: exit,
            center: Point {
                x: entry.x + outgoing.x * radius,
                y: entry.y + outgoing.y * radius,
            },
            clockwise,
        });
    }
    let start = first.expect("a module boundary has corners");
    segments.push(Segment::Line(start));
    Contour {
        radius,
        start,
        segments,
    }
}

enum Curve {
    Vertical(f64),
    Circle { x: f64, kernel: usize, sign: f64 },
}

struct CircleKernel {
    y: f64,
    radius: f64,
}

impl CircleKernel {
    fn root(&self, height: f64) -> f64 {
        (self.radius * self.radius - (height - self.y).powi(2))
            .max(0.0)
            .sqrt()
    }
}

struct RasterEdge {
    minimum: f64,
    maximum: f64,
    curve: Curve,
}

impl RasterEdge {
    fn x_at(&self, height: f64, kernels: &[CircleKernel]) -> f64 {
        match self.curve {
            Curve::Vertical(x) => x,
            Curve::Circle { x, kernel, sign } => x + sign * kernels[kernel].root(height),
        }
    }
}

pub(super) struct ModuleRaster {
    edges: Vec<RasterEdge>,
    rows: Vec<Vec<usize>>,
    kernels: Vec<CircleKernel>,
    row_kernels: Vec<Vec<usize>>,
    roots: Vec<f64>,
    intersections: Vec<f64>,
    boundary: Vec<f64>,
    delta: Vec<i32>,
}

impl ModuleRaster {
    pub fn repeats_previous_row(&self, y: usize) -> bool {
        y > 0
            && self.row_kernels[y].is_empty()
            && self.rows[y] == self.rows[y - 1]
            && self.rows[y].iter().all(|&index| {
                let edge = &self.edges[index];
                edge.minimum <= (y - 1) as f64 && edge.maximum >= (y + 1) as f64
            })
    }

    /// Eight vertical samples with exact horizontal interval coverage. Long
    /// solid spans use a difference array instead of touching every pixel for
    /// every sample. Circles are evaluated analytically, without a tessellator.
    pub fn row(&mut self, y: usize, output: &mut [u8]) {
        self.boundary.fill(0.0);
        self.delta.fill(0);
        let samples = if self.row_kernels[y].is_empty()
            && self.rows[y].iter().all(|index| {
                let edge = &self.edges[*index];
                edge.minimum <= y as f64 && edge.maximum >= (y + 1) as f64
            }) {
            1
        } else {
            RASTER_SAMPLES
        };
        for sample in 0..samples {
            let height = y as f64 + (sample as f64 + 0.5) / samples as f64;
            // All module corners at the same height/radius share a root. This
            // replaces hundreds of repeated square roots with a few per row.
            for index in &self.row_kernels[y] {
                self.roots[*index] = self.kernels[*index].root(height);
            }
            self.intersections.clear();
            for index in &self.rows[y] {
                let edge = &self.edges[*index];
                if height < edge.minimum || height >= edge.maximum {
                    continue;
                }
                let x = match edge.curve {
                    Curve::Vertical(x) => x,
                    Curve::Circle { x, kernel, sign } => x + sign * self.roots[kernel],
                };
                self.intersections.push(x.clamp(0.0, output.len() as f64));
            }
            // Boundaries keep their order between row samples. Retain a
            // fallback for any order changes near an endpoint.
            if self.intersections.windows(2).any(|pair| pair[0] > pair[1]) {
                self.intersections.sort_unstable_by(f64::total_cmp);
            }
            debug_assert!(self.intersections.len().is_multiple_of(2));
            for span in self.intersections.as_chunks::<2>().0 {
                let left = span[0];
                let right = span[1];
                let start = left.floor() as usize;
                let end = right.floor() as usize;
                if start >= output.len() {
                    continue;
                }
                if start == end {
                    self.boundary[start] += right - left;
                } else {
                    self.boundary[start] += 1.0 - left.fract();
                    if end < output.len() {
                        self.boundary[end] += right.fract();
                    }
                    self.delta[start + 1] += 1;
                    self.delta[end] -= 1;
                }
            }
        }
        let mut interior = 0;
        for (x, pixel) in output.iter_mut().enumerate() {
            interior += self.delta[x];
            let coverage = self.boundary[x] + f64::from(interior);
            *pixel = if coverage <= 0.0 {
                0
            } else if coverage >= samples as f64 {
                255
            } else {
                (coverage * 255.0 / samples as f64).round() as u8
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EcLevel, encode_text};

    #[test]
    fn coordinates_keep_leading_fractional_zeros_and_round_to_six_places() {
        for (x, y, expected) in [
            (0.03, 10.50, "0.03 10.5"),
            (123.000001, 209.9999999, "123.000001 210"),
            (9.0, 100.0123456, "9 100.012346"),
        ] {
            let mut point = String::new();
            write_point(&mut point, Point { x, y });
            assert_eq!(point, expected);
        }
    }

    fn geometry(symbol: &Symbol, style: &Style, size: usize) -> ModuleGeometry {
        let finders = FinderLayout::new(symbol.size, style.margin as usize, size);
        ModuleGeometry::new(symbol, style, &finders)
    }

    fn rounded_style(margin: u32) -> Style {
        Style {
            module_style: ModuleStyle::Rounded,
            margin,
            ..Style::default()
        }
    }

    #[test]
    fn module_styles_control_gaps_joins_and_corners_independently_of_finders() {
        let mut symbol = encode_text("a", EcLevel::Low).unwrap();
        symbol.modules.fill(false);
        for (x, y) in [(10, 10), (11, 10), (10, 11)] {
            symbol.modules[y * symbol.size + x] = true;
        }
        let size = symbol.size * 40;
        // Sample the horizontal and vertical joins of the L, then its outer and inner corners.
        let samples = [(440, 420), (420, 440), (405, 405), (440, 440)];
        for (module_style, expected) in [
            (ModuleStyle::Rounded, [true, true, true, true]),
            (ModuleStyle::RoundedBlocks, [true, true, false, false]),
            (ModuleStyle::RoundedSquares, [false, false, true, false]),
            (ModuleStyle::Dots, [false, false, false, false]),
            (ModuleStyle::HorizontalBars, [true, false, false, false]),
            (ModuleStyle::VerticalBars, [false, true, false, false]),
        ] {
            for finder_style in [FinderStyle::Square, FinderStyle::Rounded] {
                let style = Style {
                    module_style,
                    finder_style: Some(finder_style),
                    margin: 0,
                    ..Style::default()
                };
                let mut raster = geometry(&symbol, &style, size).raster(size, symbol.size);
                let mut row = vec![0; size];
                let mut at = |(x, y): (usize, usize)| {
                    raster.row(y, &mut row);
                    row[x]
                };
                assert_eq!(
                    samples.map(|point| at(point) >= 128),
                    expected,
                    "{module_style:?}"
                );
                let corner = if finder_style == FinderStyle::Square {
                    255
                } else {
                    0
                };
                assert_eq!(at((2, 2)), corner, "outer finder corner");
                assert_eq!(at((85, 85)), corner, "corner of the finder center");
                assert_eq!(at((140, 140)), 255, "center of the finder");
            }
        }
    }

    #[test]
    fn all_two_by_two_connections_preserve_module_centers() {
        for mask in 0..16 {
            let mut symbol = Symbol {
                size: 21,
                modules: vec![false; 21 * 21],
                version: 1,
                mask: 0,
            };
            for index in 0..4 {
                symbol.modules[(10 + index / 2) * 21 + 10 + index % 2] = mask & (1 << index) != 0;
            }
            let mut raster = geometry(&symbol, &rounded_style(0), 210).raster(210, 21);
            let mut row = vec![0; 210];
            for y in 0..2 {
                raster.row((10 + y) * 10 + 5, &mut row);
                for x in 0..2 {
                    assert_eq!(
                        row[(10 + x) * 10 + 5],
                        if symbol.module(10 + x, 10 + y) {
                            255
                        } else {
                            0
                        },
                        "mask {mask}"
                    );
                }
            }
        }
    }

    #[test]
    fn finder_axes_keep_square_module_pixel_boundaries_at_fractional_scales() {
        for text in ["a".to_owned(), "x".repeat(450)] {
            let symbol = encode_text(&text, EcLevel::Quartile).unwrap();
            let extent = symbol.size + 8;
            for size in [extent, extent + 1, 256, 512, 1024] {
                let mut raster = geometry(&symbol, &rounded_style(4), size).raster(size, extent);
                let mut row = vec![0; size];
                let align = |module: usize| (module * size).div_ceil(extent);
                for (left, top) in [(4, 4), (symbol.size - 3, 4), (4, symbol.size - 3)] {
                    let center_x = (align(left + 2) + align(left + 5)) / 2;
                    let center_y = (align(top + 2) + align(top + 5)) / 2;
                    let expected = |x, y| {
                        if symbol.module(x * extent / size - 4, y * extent / size - 4) {
                            255
                        } else {
                            0
                        }
                    };
                    raster.row(center_y, &mut row);
                    for (x, pixel) in row
                        .iter()
                        .enumerate()
                        .take(align(left + 7))
                        .skip(align(left))
                    {
                        assert_eq!(*pixel, expected(x, center_y), "horizontal, {size}px");
                    }
                    for y in align(top)..align(top + 7) {
                        raster.row(y, &mut row);
                        assert_eq!(row[center_x], expected(center_x, y), "vertical, {size}px");
                    }
                }
            }
        }
    }

    #[test]
    fn rounded_symbols_preserve_encoded_dark_and_light_centers() {
        for text in [
            "a".to_owned(),
            "https://example.com/ābols?日本語=✓".to_owned(),
            "https://example.com/".repeat(30),
        ] {
            for level in [
                EcLevel::Low,
                EcLevel::Medium,
                EcLevel::Quartile,
                EcLevel::High,
            ] {
                let symbol = encode_text(&text, level).unwrap();
                let extent = symbol.size + 8;
                let mut raster =
                    geometry(&symbol, &rounded_style(4), extent * 10).raster(extent * 10, extent);
                let mut row = vec![0; extent * 10];
                for y in 0..symbol.size {
                    raster.row((y + 4) * 10 + 5, &mut row);
                    for x in 0..symbol.size {
                        assert_eq!(
                            row[(x + 4) * 10 + 5] >= 128,
                            symbol.module(x, y),
                            "version {}, ({x}, {y})",
                            symbol.version
                        );
                    }
                }
            }
        }
    }
}
