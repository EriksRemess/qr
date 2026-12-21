import { performance } from "node:perf_hooks";

import { createLogoPng } from "../example/logo.js";
import { QrRenderer } from "../index.js";

const warmup = positiveInteger(process.env.QR_BENCH_WARMUP, 50);
const svgIterations = positiveInteger(process.env.QR_BENCH_SVG_ITERATIONS, 2_000);
const pngIterations = positiveInteger(process.env.QR_BENCH_PNG_ITERATIONS, 200);
const vary = process.env.QR_BENCH_VARY === "1";

function positiveInteger(value, fallback) {
  const parsed = Number.parseInt(value ?? "", 10);
  return Number.isInteger(parsed) && parsed > 0 ? parsed : fallback;
}

function payload(bytes) {
  const seed = "https://example.com/path?q=qr-native-benchmark&";
  return seed.repeat(Math.ceil(bytes / seed.length)).slice(0, bytes);
}

function run(format, size, { bytes = 32, moduleStyle = "square", logoPng, caption } = {}) {
  const iterations = format === "svg" ? svgIterations : pngIterations;
  const renderer = new QrRenderer({ errorCorrection: "high", foreground: "#172554", moduleStyle, logoPng });
  const name = `${format.toUpperCase()} ${moduleStyle} ${bytes}B ${size}px` +
    (logoPng ? " + logo" : "") + (caption ? ` + ${caption.name}` : "");
  const text = payload(bytes);
  const options = { size };
  // Prepare inputs before timing so URL and caption generation do not count as rendering.
  const inputs = Array.from({ length: vary ? warmup + iterations : 1 }, (_, index) => {
    const id = (index * 7919).toString(36).padStart(8, "0");
    const url = vary ? text.slice(0, -8) + id : text;
    return {
      url,
      output: caption ? { size, captionLines: caption.lines(url, id) } : options,
    };
  });
  const render = (index) => {
    const { url, output } = inputs[vary ? index : 0];
    return renderer[format](url, output);
  };
  for (let index = 0; index < warmup; index += 1) {
    render(index);
  }

  let sample;
  const started = performance.now();
  for (let index = 0; index < iterations; index += 1) {
    sample = render(warmup + index);
  }
  const elapsedMs = performance.now() - started;
  const msPerOp = elapsedMs / iterations;
  const outputBytes = typeof sample === "string" ? Buffer.byteLength(sample) : sample.byteLength;
  return { name, msPerOp, opsPerSecond: 1_000 / msPerOp, outputBytes };
}

const rows = [];
for (const bytes of [32, 256, 1_024]) {
  rows.push(run("svg", 512, { bytes }));
}
for (const size of [256, 512, 1_024, 4_096]) {
  rows.push(run("png", size));
}
for (const moduleStyle of ["rounded", "dots", "rounded-squares", "horizontal-bars", "vertical-bars", "rounded-blocks"]) {
  rows.push(run("svg", 512, { moduleStyle }));
}
for (const moduleStyle of ["rounded", "dots"]) {
  rows.push(run("png", 1_024, { moduleStyle }));
}
const logoPng = createLogoPng();
const caption = { name: "caption", lines: url => ["Scan this QR code", url] };
const japanese = {
  name: "Japanese caption",
  lines: (_, id) => ["イベント会場のご案内", `チケット番号 ${id}`],
};
rows.push(run("svg", 512, { caption }));
rows.push(run("svg", 512, { caption: japanese }));
rows.push(run("png", 512, { caption }));
rows.push(run("png", 1_024, { logoPng }));
rows.push(run("png", 1_024, { logoPng, caption }));

const nameWidth = Math.max(...rows.map(({ name }) => name.length));
console.log(`Node ${process.version} ${process.platform}-${process.arch}`);
console.log(`warmup=${warmup} svgIterations=${svgIterations} pngIterations=${pngIterations} vary=${vary}\n`);
console.log(
  `${"benchmark".padEnd(nameWidth)}  ${"ops/s".padStart(12)}  ${"ms/op".padStart(10)}  ${"bytes".padStart(10)}`,
);
console.log("-".repeat(nameWidth + 38));
for (const row of rows) {
  console.log(
    `${row.name.padEnd(nameWidth)}  ${row.opsPerSecond.toFixed(1).padStart(12)}  ` +
    `${row.msPerOp.toFixed(4).padStart(10)}  ${String(row.outputBytes).padStart(10)}`,
  );
}
