import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const mobileDir = path.resolve(__dirname, "..");
const hubDir = path.join(mobileDir, "hub");
const templatePath = path.join(hubDir, "template.html");
const stylesEntryPath = path.join(hubDir, "styles", "index.css");
const scriptEntryPath = path.join(hubDir, "src", "main.ts");
const outputPath = path.join(mobileDir, "www", "index.html");

const STYLE_PLACEHOLDER = "<!-- HUB_STYLES -->";
const SCRIPT_PLACEHOLDER = "<!-- HUB_SCRIPT -->";

function normalizeLf(text) {
  return text.replace(/\r\n/g, "\n");
}

function escapeInlineScript(js) {
  return js.replace(/<\/script/gi, "<\\/script");
}

function escapeInlineStyle(css) {
  return css.replace(/<\/style/gi, "<\\/style");
}

async function main() {
  const [templateRaw, cssResult, jsResult] = await Promise.all([
    readFile(templatePath, "utf8"),
    build({
      entryPoints: [stylesEntryPath],
      bundle: true,
      write: false,
      minify: false,
      logLevel: "silent",
    }),
    build({
      entryPoints: [scriptEntryPath],
      bundle: true,
      format: "iife",
      target: "es2020",
      write: false,
      minify: false,
      logLevel: "silent",
    }),
  ]);

  const template = normalizeLf(templateRaw);
  if (!template.includes(STYLE_PLACEHOLDER)) {
    throw new Error(`Missing placeholder ${STYLE_PLACEHOLDER} in ${templatePath}`);
  }
  if (!template.includes(SCRIPT_PLACEHOLDER)) {
    throw new Error(`Missing placeholder ${SCRIPT_PLACEHOLDER} in ${templatePath}`);
  }

  const cssText = escapeInlineStyle(normalizeLf(cssResult.outputFiles[0].text).trimEnd());
  const jsText = escapeInlineScript(normalizeLf(jsResult.outputFiles[0].text).trimEnd());

  const html = template
    .replace(STYLE_PLACEHOLDER, () => `<style>\n${cssText}\n    </style>`)
    .replace(SCRIPT_PLACEHOLDER, () => `<script>\n${jsText}\n    </script>`);

  await mkdir(path.dirname(outputPath), { recursive: true });
  await writeFile(outputPath, html, "utf8");

  console.log(
    `Built mobile/www/index.html (${Buffer.byteLength(html, "utf8")} bytes; CSS ${Buffer.byteLength(cssText, "utf8")} bytes, JS ${Buffer.byteLength(jsText, "utf8")} bytes)`,
  );
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
