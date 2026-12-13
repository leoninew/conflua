import { copyFile, mkdir, rm, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const portalDir = path.resolve(__dirname, "..");
const repoRoot = path.resolve(portalDir, "..");
const srcDir = path.join(portalDir, "src");
const distDir = path.join(portalDir, "dist");

const PORTAL_IMAGES = [
  "portal-hero-zh.png",
  "portal-hero-en.png",
  "portal-dag-zh.png",
  "portal-dag-en.png",
];

const ILLUSTRATIONS = [
  "conflua-architecture.png",
  "conflua-architecture-en.png",
  "conflua-pairing-flow-zh.png",
  "conflua-pairing-flow-en.png",
];

async function copyRequired(from, to) {
  await stat(from);
  await mkdir(path.dirname(to), { recursive: true });
  await copyFile(from, to);
}

async function main() {
  await rm(distDir, { recursive: true, force: true });
  await mkdir(path.join(distDir, "en"), { recursive: true });
  await mkdir(path.join(distDir, "portal", "images"), { recursive: true });

  await Promise.all([
    copyRequired(path.join(srcDir, "index.zh.html"), path.join(distDir, "index.html")),
    copyRequired(path.join(srcDir, "index.en.html"), path.join(distDir, "en", "index.html")),
    copyRequired(path.join(srcDir, "portal.css"), path.join(distDir, "portal", "portal.css")),
    copyRequired(path.join(srcDir, "portal.js"), path.join(distDir, "portal", "portal.js")),
    copyRequired(path.join(srcDir, "manifest.webmanifest"), path.join(distDir, "manifest.webmanifest")),
    copyRequired(path.join(srcDir, "robots.txt"), path.join(distDir, "robots.txt")),
    copyRequired(path.join(srcDir, "sitemap.xml"), path.join(distDir, "sitemap.xml")),
    copyRequired(
      path.join(repoRoot, "web", "public", "conflua.png"),
      path.join(distDir, "portal", "images", "conflua.png"),
    ),
    ...PORTAL_IMAGES.map((filename) =>
      copyRequired(
        path.join(srcDir, "images", filename),
        path.join(distDir, "portal", "images", filename),
      ),
    ),
    ...ILLUSTRATIONS.map((filename) =>
      copyRequired(
        path.join(repoRoot, "help", "content", "illustrations", filename),
        path.join(distDir, "portal", "images", filename),
      ),
    ),
  ]);

  console.log(`Built portal/dist (${PORTAL_IMAGES.length + ILLUSTRATIONS.length + 1} images, ZH + EN landing pages)`);
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
