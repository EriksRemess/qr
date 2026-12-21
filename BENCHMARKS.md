# Benchmarks

## Run

```sh
npm run bench
```

This builds the release addon and measures the public Node.js API. Defaults are
50 warmups per case, 2,000 SVG iterations, and 200 PNG iterations. Each case
reuses one payload by default. Set `QR_BENCH_VARY=1` to change the URL on
every call, including the second caption line when present. The following command
also shortens the run.

```sh
QR_BENCH_VARY=1 \
QR_BENCH_WARMUP=15 \
QR_BENCH_SVG_ITERATIONS=500 \
QR_BENCH_PNG_ITERATIONS=50 \
npm run bench
```

## Cases

| Format | Style | Payload | Output size |
| --- | --- | --- | --- |
| SVG | square | 32, 256, 1024 bytes | 512px |
| PNG | square | 32 bytes | 256, 512, 1024, 4096px |
| SVG | all six additional module styles | 32 bytes | 512px |
| PNG | rounded, dots | 32 bytes | 1024px |
| SVG and PNG | square with two caption lines | 32 bytes | 512px |
| SVG | square with a two-line Japanese caption | 32 bytes | 512px |
| PNG | square with logo, with and without caption | 32 bytes | 1024px |

All cases use high error correction and the default four-module margin.
The Japanese caption exercises glyphs outside the SVG path cache. Its second
line includes a ticket number that varies with the URL. Logo cases use the
example's generated 384 × 160 PNG. Results report
operations/second, mean milliseconds per operation, and the final output's
byte count.

Timing includes encoding and rendering. It excludes input preparation, renderer
construction, logo decoding, SVG viewer rendering, filesystem access, and HTTP handling.
These synchronous loop averages do not measure concurrency or tail latency.

Run `npm test` before measuring. Record the CPU, OS/libc, Node/Rust versions,
build flags, and benchmark settings when comparing results.

## Renderer comparison — 2026-12-21

Median throughput from five runs per build, alternating order on one core of
an AMD Ryzen 9 5950X. Both used Linux x86-64/glibc 2.44, Node 26.13.1,
Rust 1.100.1, the release profile and the same lockfile. The expanded benchmark
ran against the addon from `7f96eed` and the optimized addon with the changing
inputs and iteration counts shown above.

| Case | Before (ops/s) | After (ops/s) | Speedup |
| --- | ---: | ---: | ---: |
| SVG square 32B 512px | 23,468.3 | 26,021.9 | 1.11× |
| SVG square 256B 512px | 4,025.9 | 4,458.1 | 1.11× |
| SVG square 1024B 512px | 1,182.4 | 1,279.5 | 1.08× |
| PNG square 32B 256px | 9,021.7 | 9,334.9 | 1.03× |
| PNG square 32B 512px | 1,448.1 | 4,554.2 | 3.14× |
| PNG square 32B 1024px | 1,285.7 | 1,488.6 | 1.16× |
| PNG square 32B 4096px | 39.7 | 106.8 | 2.69× |
| SVG rounded 32B 512px | 5,981.1 | 10,255.5 | 1.71× |
| SVG dots 32B 512px | 2,547.9 | 7,609.6 | 2.99× |
| SVG rounded-squares 32B 512px | 2,543.9 | 7,319.8 | 2.88× |
| SVG horizontal-bars 32B 512px | 4,111.1 | 10,977.5 | 2.67× |
| SVG vertical-bars 32B 512px | 4,184.3 | 11,053.7 | 2.64× |
| SVG rounded-blocks 32B 512px | 6,617.0 | 10,636.6 | 1.61× |
| PNG rounded 32B 1024px | 297.2 | 335.8 | 1.13× |
| PNG dots 32B 1024px | 175.4 | 195.4 | 1.11× |
| SVG square 32B 512px + caption | 4,527.4 | 14,232.2 | 3.14× |
| SVG square 32B 512px + Japanese caption | 5,892.5 | 7,240.9 | 1.23× |
| PNG square 32B 512px + caption | 1,526.2 | 1,738.8 | 1.14× |
| PNG square 32B 1024px + logo | 521.3 | 682.7 | 1.31× |
| PNG square 32B 1024px + logo + caption | 339.5 | 439.0 | 1.29× |

The 512px square PNG baseline was sensitive to the workload. Running just
that size in fresh processes with 50 warmups and 300 changing URLs gave
4,136 vs 4,573 ops/s (1.11×), also medians of five runs. Use that comparison
for a service that renders only 512px square PNGs.

For six consecutive 4096px square PNGs, median peak Node process RSS across
three fresh processes per build fell from 61.7 to 45.2 MiB. A separate set
of 380 SVG and PNG outputs matched byte for byte, covering all module and
finder styles, transparent colors, logos, captions, and size boundaries.

## Renderer comparison — 2026-11-24

Median throughput from three runs of the default benchmark per build, alternating
build order on one core of an AMD Ryzen 9 5950X. Both builds used Linux
x86-64/glibc 2.44, Node 26.13.1, Rust 1.100.0, the same updated dependencies
and the release profile. The baseline used the renderer from `2cd54e2`.

| Case | Before (ops/s) | After (ops/s) | Speedup | Before (bytes) | After (bytes) |
| --- | ---: | ---: | ---: | ---: | ---: |
| SVG square 32B 512px | 7,505 | 27,534 | 3.67× | 4,027 | 4,027 |
| SVG square 256B 512px | 921 | 4,326 | 4.70× | 25,689 | 25,689 |
| SVG square 1024B 512px | 258 | 1,210 | 4.68× | 98,078 | 98,078 |
| PNG square 32B 256px | 3,099 | 9,568 | 3.09× | 11,026 | 2,726 |
| PNG square 32B 512px | 1,577 | 2,749 | 1.74× | 22,907 | 4,196 |
| PNG square 32B 1024px | 692 | 1,338 | 1.93× | 50,343 | 8,233 |
| SVG rounded 32B 512px | 3,184 | 6,777 | 2.13× | 23,853 | 23,853 |
| PNG rounded 32B 1024px | 183 | 301 | 1.65× | 136,036 | 99,375 |

A second comparison varied the URL on every timed call, using the same inputs
for both builds. Across five alternating runs, square SVG throughput improved
3.94–4.65× across the three payload lengths. The 512px square PNG improved
2.72× and the 1024px rounded PNG improved 1.66×.

## Recorded sample — 2026-10-01

AMD Ryzen 9 5950X; Linux x86-64/glibc 2.43; Node 26.10.0; Rust 1.98.1.
Release profile with thin LTO and one codegen unit; default iteration counts.
PNG uses RGBA, Sub filtering, and RLE compression.

| Case | Operations/second | Milliseconds/operation | Output bytes |
| --- | ---: | ---: | ---: |
| SVG square, 32 B, 512px | 8,041.5 | 0.1244 | 4,027 |
| SVG square, 256 B, 512px | 997.4 | 1.0026 | 25,689 |
| SVG square, 1024 B, 512px | 278.1 | 3.5961 | 98,078 |
| PNG square, 32 B, 256px | 2,770.0 | 0.3610 | 11,026 |
| PNG square, 32 B, 512px | 1,762.0 | 0.5675 | 22,907 |
| PNG square, 32 B, 1024px | 738.6 | 1.3539 | 50,343 |
| SVG rounded, 32 B, 512px | 3,339.8 | 0.2994 | 23,853 |
| PNG rounded, 32 B, 1024px | 190.6 | 5.2462 | 136,036 |

Rerun on the target machine after code or toolchain changes.
