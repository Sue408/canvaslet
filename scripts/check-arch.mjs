import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

const ROOT = process.cwd();
const IGNORE_DIRS = new Set([
  ".git",
  "node_modules",
  "dist",
  "target",
  "docs",
  "public",
  ".vscode",
  "gen",
  "icons",
  "coverage",
]);

const CODE_EXT = new Set([".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".vue"]);
const CSS_EXT = new Set([".css", ".scss"]);
const CODE_MAX = 500;
const CSS_MAX = 1000;

const files = [];
function walk(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      if (IGNORE_DIRS.has(entry.name)) continue;
      walk(join(dir, entry.name));
    } else if (entry.isFile()) {
      files.push(join(dir, entry.name));
    }
  }
}
walk(ROOT);

function countLines(text) {
  if (!text) return 0;
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  if (lines[lines.length - 1] === "") lines.pop();
  return lines.length;
}

function styleLines(sfc) {
  let total = 0;
  for (const match of sfc.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/gi)) {
    total += countLines(match[1]);
  }
  return total;
}

const errors = [];
const counts = { code: 0, css: 0 };

for (const file of files) {
  const rel = relative(ROOT, file).split(sep).join("/");
  const ext = file.slice(file.lastIndexOf(".")).toLowerCase();
  const isCode = CODE_EXT.has(ext);
  const isCss = CSS_EXT.has(ext);
  if (!isCode && !isCss) continue;

  const text = readFileSync(file, "utf8");
  const lines = countLines(text);
  if (isCode) counts.code++;
  if (isCss) counts.css++;

  if (isCode && lines > CODE_MAX) {
    errors.push(`${rel}: ${lines} 行，超过代码文件上限 ${CODE_MAX}`);
  }
  if (isCss && lines > CSS_MAX) {
    errors.push(`${rel}: ${lines} 行，超过 CSS 上限 ${CSS_MAX}`);
  }
  if (ext === ".vue" && styleLines(text) > CSS_MAX) {
    errors.push(`${rel}: <style> 合计 ${styleLines(text)} 行，超过 CSS 上限 ${CSS_MAX}`);
  }

  if (ext === ".rs" && rel.startsWith("src-tauri/src/") && !rel.startsWith("src-tauri/src/os/")) {
    if (/\b(?:windows|windows_sys|webview2_com)::/.test(text)) {
      errors.push(`${rel}: 只有 src-tauri/src/os/ 下的代码可以直接使用 windows / windows_sys / webview2_com`);
    }
  }

  if (ext === ".rs" && rel.startsWith("src-tauri/src/domain/")) {
    if (/\b(?:tauri|windows|windows_sys|webview2_com)::/.test(text) || /\bHWND\b/.test(text)) {
      errors.push(`${rel}: domain 层不得依赖 tauri / windows / HWND`);
    }
  }

  if (rel.startsWith("src/") && rel !== "src/console/api/tauri.ts" && /@tauri-apps\/api/.test(text)) {
    errors.push(`${rel}: 只有 src/console/api/tauri.ts 可以导入 @tauri-apps/api`);
  }

  if (
    /^src\/console\/(views|shell|dialogs)\//.test(rel) &&
    /(?:from\s+|import\s*\(\s*)["'][^"']*api\/(?:tauri|mock)["']/.test(text)
  ) {
    errors.push(`${rel}: views / shell / dialogs 不得直接导入 api/tauri 或 api/mock`);
  }
}

if (errors.length > 0) {
  console.error(`架构门禁失败（${errors.length} 项）：`);
  for (const err of errors) console.error(`  - ${err}`);
  process.exit(1);
}

console.log(`架构门禁通过：代码 ${counts.code} 个（≤${CODE_MAX} 行）、CSS ${counts.css} 个（≤${CSS_MAX} 行）`);
