import { createLogoPng, logoSvg } from "./logo.js";
import { renderStyles } from "./render-styles.js";

const text = process.argv[2] ?? "https://example.com/qr-demo";
const outputDirectory = new URL("./output/generic/", import.meta.url);
const options = {
  background: "#eff6ffff",
  errorCorrection: "high",
  foreground: "#172554ff",
  logoBackground: "#ffffff00",
  logoPadding: 0.25,
  logoScale: 0.22,
  margin: 2,
};
const logo = { logoPng: createLogoPng(), logoSvg };
const count = await renderStyles({ text, outputDirectory, options, logo });

console.log(`Generated ${count} SVG and PNG files for ${text} in example/output/generic/`);
