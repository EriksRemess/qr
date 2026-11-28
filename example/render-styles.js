import { mkdir, writeFile } from "node:fs/promises";

import { QrRenderer } from "../index.js";

const moduleStyles = ["square", "rounded", "rounded-squares", "dots", "horizontal-bars", "vertical-bars", "rounded-blocks"];
const finderStyles = ["square", "soft", "rounded"];

export async function renderStyles({ text, outputDirectory, options, logo }) {
  await mkdir(outputDirectory, { recursive: true });
  let files = 0;
  for (const moduleStyle of moduleStyles) {
    const stem = moduleStyle === "square" ? "qr" : `qr-${moduleStyle}`;
    const defaultFinder = moduleStyle === "rounded" ? "soft" : "square";
    for (const finderStyle of finderStyles) {
      const design = finderStyle === defaultFinder ? stem : `${stem}-${finderStyle}-finders`;
      for (const branded of [true, false]) {
        const filename = branded ? design : `${design}-plain`;
        const renderer = new QrRenderer({ ...options, moduleStyle, finderStyle, ...(branded ? logo : {}) });
        await Promise.all([
          writeFile(new URL(`${filename}.svg`, outputDirectory), renderer.svg(text, { size: 512 }), "utf8"),
          writeFile(new URL(`${filename}.png`, outputDirectory), renderer.png(text, { size: 1_024 })),
        ]);
        files += 2;
      }
    }
  }
  return files;
}
