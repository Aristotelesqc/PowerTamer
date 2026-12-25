#!/usr/bin/env node
/**
 * Draw the Mermaid diagrams of the repository's Markdown files as light and dark SVG pictures,
 * without a browser, and wrap each diagram in a <picture> + <details> block. GitHub Mobile shows
 * the picture; the Mermaid source stays editable in place, below it.
 *
 * Usage:
 *   node tools/mermaid-render/render.mjs [--check] [--root DIR]
 */

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const START_MARKER = '<!-- mermaid-render:start -->';
export const END_MARKER = '<!-- mermaid-render:end -->';
export const IGNORE_NEXT_MARKER = '<!-- mermaid-render:ignore -->';
export const IGNORE_FILE_MARKER = '<!-- mermaid-render:ignore-file -->';
/** The tool's own repository: npm starts its scripts in the folder of package.json, not here. */
export const REPO_ROOT = fileURLToPath(new URL('../../', import.meta.url));
export const DEFAULT_OUTPUT_DIR = 'docs/.mermaid';
export const RENDER_KEY = 'mermaid-13-default-dark-v1';

// AGENTS.md: a research report stays as the model wrote it. References are third-party copies.
const IGNORED_PREFIXES = ['docs/references/', 'docs/research/'];

const FENCE_OPEN_RE = /^ {0,3}(`{3,}|~{3,})[ \t]*([^\n]*)$/;
// A fence that is indented, quoted or in a list item. Wrapped, a diagram there would leave its list.
const NESTED_FENCE_RE =
  /^(?=[ \t>*+\-\d])[ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)*(`{3,}(?!.*`)|~{3,})[ \t]*([^ \t]*)/;

export function normalizeLineEndings(text) {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

export function diagramHash(source, renderKey = RENDER_KEY) {
  const normalized = normalizeLineEndings(source);
  return createHash('sha256')
    .update(`${renderKey}\n${normalized}`, 'utf8')
    .digest('hex')
    .slice(0, 12);
}

export function escapeHtmlAttr(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');
}

export function extractAltText(source) {
  const normalized = normalizeLineEndings(source);

  const accMatch = /^\s*accTitle\s*:\s*(.+?)\s*$/m.exec(normalized);
  if (accMatch && accMatch[1]) {
    return accMatch[1].trim();
  }

  const frontMatterMatch = /^---\n([\s\S]*?)\n---(?:\n|$)/.exec(normalized);
  if (frontMatterMatch) {
    const titleMatch = /^\s*title\s*:\s*(.+?)\s*$/m.exec(frontMatterMatch[1]);
    if (titleMatch && titleMatch[1]) {
      const raw = titleMatch[1].trim();
      const unquoted =
        (raw.startsWith('"') && raw.endsWith('"')) || (raw.startsWith("'") && raw.endsWith("'"))
          ? raw.slice(1, -1)
          : raw;
      if (unquoted.trim()) return unquoted.trim();
    }
  }

  return 'Mermaid diagram';
}

export function chooseBacktickFence(source) {
  let maxRun = 0;
  for (const line of normalizeLineEndings(source).split('\n')) {
    const match = /^ {0,3}(`+)/.exec(line);
    if (match && match[1].length > maxRun) {
      maxRun = match[1].length;
    }
  }
  return '`'.repeat(Math.max(3, maxRun + 1));
}

function isClosingFence(line, fenceChar, fenceLen) {
  const trimmedStart = line.replace(/^ {0,3}/, '');
  if (!trimmedStart.startsWith(fenceChar)) return false;
  let count = 0;
  while (count < trimmedStart.length && trimmedStart[count] === fenceChar) {
    count += 1;
  }
  return count >= fenceLen && trimmedStart.slice(count).trim() === '';
}

function parseFenceOpen(line) {
  const match = FENCE_OPEN_RE.exec(line);
  if (!match) return null;
  const marker = match[1];
  const info = match[2].trim();
  const fenceChar = marker[0];
  // CommonMark: backtick fence info strings cannot contain backticks.
  if (fenceChar === '`' && info.includes('`')) return null;
  const lang = info.split(/\s+/)[0]?.toLowerCase() ?? '';
  return { fenceChar, fenceLen: marker.length, lang };
}

function extractMermaidFromManagedBlock(innerLines, filePosixPath, startLineNumber) {
  for (let i = 0; i < innerLines.length; i += 1) {
    const open = parseFenceOpen(innerLines[i]);
    if (!open || open.lang !== 'mermaid') continue;
    for (let j = i + 1; j < innerLines.length; j += 1) {
      if (isClosingFence(innerLines[j], open.fenceChar, open.fenceLen)) {
        return innerLines.slice(i + 1, j).join('\n');
      }
    }
    throw new Error(
      `Unclosed mermaid fence inside managed block at ${filePosixPath}:${startLineNumber}`,
    );
  }
  throw new Error(
    `Managed block without a mermaid source fence at ${filePosixPath}:${startLineNumber}`,
  );
}

function buildManagedBlock(source, lightRelPosix, darkRelPosix) {
  const alt = escapeHtmlAttr(extractAltText(source));
  const fence = chooseBacktickFence(source);
  return [
    START_MARKER,
    '<picture>',
    `  <source media="(prefers-color-scheme: dark)" srcset="${darkRelPosix}">`,
    `  <img alt="${alt}" src="${lightRelPosix}">`,
    '</picture>',
    '',
    '<details>',
    '<summary>Mermaid source</summary>',
    '',
    `${fence}mermaid`,
    source,
    fence,
    '',
    '</details>',
    '', // Without it, a line of text right after the block would not be read as Markdown.
    END_MARKER,
  ];
}

/**
 * Transform a Markdown document, converting bare `mermaid` fenced blocks and refreshing
 * existing `<!-- mermaid-render:start -->` managed blocks.
 */
export function transformMarkdown(
  markdown,
  { filePosixPath, outputDirPosix = DEFAULT_OUTPUT_DIR, renderKey = RENDER_KEY },
) {
  const usesCrlf = markdown.includes('\r\n');
  const normalized = normalizeLineEndings(markdown);
  if (normalized.includes(IGNORE_FILE_MARKER)) {
    return { content: markdown, diagrams: [] };
  }

  const lines = normalized.split('\n');
  const out = [];
  const diagrams = [];
  const fileDirPosix = path.posix.dirname(filePosixPath);
  let ignoreNext = false;
  let i = 0;

  const emitDiagram = (source, lineNumber) => {
    const hash = diagramHash(source, renderKey);
    const lightSvgPosix = path.posix.join(outputDirPosix, `${hash}-light.svg`);
    const darkSvgPosix = path.posix.join(outputDirPosix, `${hash}-dark.svg`);
    const lightRel = path.posix.relative(fileDirPosix, lightSvgPosix);
    const darkRel = path.posix.relative(fileDirPosix, darkSvgPosix);
    diagrams.push({
      hash,
      source,
      lineNumber,
      lightSvgPosix,
      darkSvgPosix,
    });
    out.push(...buildManagedBlock(source, lightRel, darkRel));
  };

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (trimmed === IGNORE_NEXT_MARKER) {
      out.push(line);
      ignoreNext = true;
      i += 1;
      continue;
    }

    if (trimmed === START_MARKER) {
      let endIdx = -1;
      for (let j = i + 1; j < lines.length; j += 1) {
        if (lines[j].trim() === START_MARKER) break; // The end marker was lost: never eat the text between.
        if (lines[j].trim() === END_MARKER) {
          endIdx = j;
          break;
        }
      }
      if (endIdx === -1) {
        throw new Error(`Unclosed ${START_MARKER} at ${filePosixPath}:${i + 1}`);
      }
      const source = extractMermaidFromManagedBlock(
        lines.slice(i + 1, endIdx),
        filePosixPath,
        i + 1,
      );
      emitDiagram(source, i + 1);
      ignoreNext = false;
      i = endIdx + 1;
      continue;
    }

    // Skip non-marker multi-line HTML comments so commented-out examples stay untouched.
    if (trimmed.startsWith('<!--') && !trimmed.includes('-->')) {
      out.push(line);
      i += 1;
      while (i < lines.length) {
        out.push(lines[i]);
        const closes = lines[i].includes('-->');
        i += 1;
        if (closes) break;
      }
      ignoreNext = false;
      continue;
    }

    const nested = NESTED_FENCE_RE.exec(line);
    if (nested) {
      if (nested[2].toLowerCase() === 'mermaid' && !ignoreNext) {
        throw new Error(
          `${filePosixPath}:${i + 1}: a mermaid fence must be at the start of a line, outside lists and ` +
            `quotes. Move it, or put ${IGNORE_NEXT_MARKER} before it.`,
        );
      }
      // The list, quote or indented fence ends at the latest where a line starts at the margin.
      const endIdx = lines.findIndex((candidate, j) => j > i && /^[^ \t>]/.test(candidate));
      const closeIdx = lines.findIndex(
        (candidate, j) =>
          j > i &&
          (endIdx === -1 || j < endIdx) &&
          isClosingFence(candidate.replace(/^[ \t>]+/, ''), nested[1][0], nested[1].length),
      );
      if (closeIdx !== -1) {
        out.push(...lines.slice(i, closeIdx + 1));
        ignoreNext = false;
        i = closeIdx + 1;
        continue;
      }
    }

    const fenceOpen = parseFenceOpen(line);
    if (fenceOpen) {
      let closeIdx = -1;
      for (let j = i + 1; j < lines.length; j += 1) {
        if (isClosingFence(lines[j], fenceOpen.fenceChar, fenceOpen.fenceLen)) {
          closeIdx = j;
          break;
        }
      }
      if (closeIdx === -1) {
        out.push(...lines.slice(i));
        break;
      }

      if (fenceOpen.lang === 'mermaid' && !ignoreNext) {
        const source = lines.slice(i + 1, closeIdx).join('\n');
        emitDiagram(source, i + 1);
      } else {
        out.push(...lines.slice(i, closeIdx + 1));
      }
      ignoreNext = false;
      i = closeIdx + 1;
      continue;
    }

    out.push(line);
    if (trimmed !== '') {
      ignoreNext = false;
    }
    i += 1;
  }

  if (diagrams.length === 0) return { content: markdown, diagrams };

  let result = out.join('\n');
  if (usesCrlf) {
    result = result.replace(/\n/g, '\r\n');
  }
  return { content: result, diagrams };
}

/** The Markdown files that Git tracks or would add, so that ignored folders are never rewritten. */
export function collectMarkdownFiles(rootDir) {
  const listed = execFileSync(
    'git',
    ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', ':(icase)*.md'],
    { cwd: rootDir, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
  );
  return [...new Set(listed.split('\0'))]
    .filter((file) => file && !IGNORED_PREFIXES.some((prefix) => file.startsWith(prefix)))
    .filter((file) => lstatSync(path.join(rootDir, file), { throwIfNoEntry: false })?.isFile())
    .sort();
}

/**
 * Mermaid writes `width="100%"`, which stretches a small diagram to the width of the page.
 * Give the picture the size of its drawing instead; the page still shrinks one that is too wide.
 */
export function withOwnSize(svg) {
  return svg.replace(/<svg\b[^>]*>/, (root) => {
    const box = /\bviewBox="\S+ \S+ ([\d.]+) ([\d.]+)"/.exec(root);
    if (!box) throw new Error('Mermaid returned an SVG without a viewBox');
    return root
      .replace(/ (?:width|height|style)="[^"]*"/g, '')
      .replace(box[0], `${box[0]} width="${box[1]}" height="${box[2]}"`);
  });
}

export async function renderSvgPair(source, hash) {
  const { createMermaid } = await import('mermaid');
  const renderOne = async (theme, variant) => {
    const instance = createMermaid();
    instance.initialize({
      deterministic: true,
      theme,
      output: { cssVariables: false },
    });
    const { svg } = await instance.render(`mermaid-${hash}-${variant}`, source);
    if (!svg || !svg.includes('<svg')) {
      throw new Error(`Mermaid returned invalid SVG for ${hash}-${variant}`);
    }
    return `${withOwnSize(svg).trimEnd()}\n`;
  };

  // Render sequentially to avoid any shared lazy-loader contention on first diagram type load.
  const light = await renderOne('default', 'light');
  const dark = await renderOne('dark', 'dark');
  return { light, dark };
}

/**
 * Scan the Markdown files, draw every diagram, and update the files, the pictures and the folder
 * of pictures. With `check`, write nothing and only report what would change.
 */
export async function syncRepo({ rootDir, check = false }) {
  const outputDirPosix = DEFAULT_OUTPUT_DIR;
  const targetFiles = collectMarkdownFiles(rootDir);

  const mdUpdates = [];
  const diagramsByHash = new Map();
  const referencedSvgNames = new Set();

  for (const relPosix of targetFiles) {
    const absPath = path.join(rootDir, ...relPosix.split('/'));
    const original = readFileSync(absPath, 'utf8');
    const { content, diagrams } = transformMarkdown(original, { filePosixPath: relPosix });

    if (content !== original) {
      mdUpdates.push({ relPosix, absPath, content });
    }

    for (const diagram of diagrams) {
      referencedSvgNames.add(`${diagram.hash}-light.svg`);
      referencedSvgNames.add(`${diagram.hash}-dark.svg`);
      if (!diagramsByHash.has(diagram.hash)) {
        diagramsByHash.set(diagram.hash, {
          ...diagram,
          originFile: relPosix,
        });
      }
    }
  }

  const outAbsDir = path.join(rootDir, ...outputDirPosix.split('/'));
  const svgWrites = [];

  for (const [hash, diagram] of diagramsByHash.entries()) {
    const lightAbs = path.join(outAbsDir, `${hash}-light.svg`);
    const darkAbs = path.join(outAbsDir, `${hash}-dark.svg`);

    const existingLight = existsSync(lightAbs) ? readFileSync(lightAbs, 'utf8') : null;
    const existingDark = existsSync(darkAbs) ? readFileSync(darkAbs, 'utf8') : null;

    let rendered;
    try {
      rendered = await renderSvgPair(diagram.source, hash);
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      throw new Error(
        `Failed to render Mermaid diagram at ${diagram.originFile}:${diagram.lineNumber}: ${msg}`,
      );
    }

    if (rendered.light !== existingLight) {
      svgWrites.push({
        relPosix: diagram.lightSvgPosix,
        absPath: lightAbs,
        content: rendered.light,
      });
    }
    if (rendered.dark !== existingDark) {
      svgWrites.push({
        relPosix: diagram.darkSvgPosix,
        absPath: darkAbs,
        content: rendered.dark,
      });
    }
  }

  const orphanSvgs = [];
  if (existsSync(outAbsDir)) {
    for (const entry of readdirSync(outAbsDir, { withFileTypes: true })) {
      if (!entry.isFile() || !entry.name.endsWith('.svg')) continue;
      if (!referencedSvgNames.has(entry.name)) {
        orphanSvgs.push({
          relPosix: path.posix.join(outputDirPosix, entry.name),
          absPath: path.join(outAbsDir, entry.name),
        });
      }
    }
  }

  if (!check) {
    if (svgWrites.length > 0) {
      mkdirSync(outAbsDir, { recursive: true });
      for (const file of svgWrites) {
        writeFileSync(file.absPath, file.content, 'utf8');
      }
    }
    for (const file of mdUpdates) {
      writeFileSync(file.absPath, file.content, 'utf8');
    }
    for (const orphan of orphanSvgs) {
      rmSync(orphan.absPath);
    }
  }

  return {
    scannedFiles: targetFiles.length,
    diagramCount: diagramsByHash.size,
    mdUpdates: mdUpdates.map((f) => f.relPosix),
    svgWrites: svgWrites.map((f) => f.relPosix),
    orphanSvgs: orphanSvgs.map((f) => f.relPosix),
    changed: mdUpdates.length > 0 || svgWrites.length > 0 || orphanSvgs.length > 0,
  };
}

function parseCliArgs(argv) {
  const options = { check: false, rootDir: REPO_ROOT };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--check') {
      options.check = true;
    } else if (argv[i] === '--root' && i + 1 < argv.length) {
      i += 1;
      options.rootDir = path.resolve(argv[i]);
    } else {
      throw new Error('Usage: node tools/mermaid-render/render.mjs [--check] [--root DIR]');
    }
  }
  return options;
}

async function main(argv = process.argv.slice(2)) {
  const options = parseCliArgs(argv);
  const summary = await syncRepo(options);
  const scanned = `(${summary.diagramCount} diagram(s) in ${summary.scannedFiles} Markdown files)`;

  if (options.check) {
    if (summary.changed) {
      console.error(`Mermaid pictures are out of date ${scanned}:`);
      for (const f of summary.mdUpdates) console.error(`  update md:     ${f}`);
      for (const f of summary.svgWrites) console.error(`  write svg:     ${f}`);
      for (const f of summary.orphanSvgs) console.error(`  remove orphan: ${f}`);
      console.error('Run these from the repository root, then commit the result:');
      console.error('  npm ci --ignore-scripts --prefix tools/mermaid-render');
      console.error('  npm --prefix tools/mermaid-render run render');
      return 1;
    }
    console.log(`Mermaid pictures are up to date ${scanned}.`);
    return 0;
  }

  console.log(
    `Mermaid pictures rendered ${scanned}: ${summary.mdUpdates.length} Markdown file(s) updated, ` +
      `${summary.svgWrites.length} picture(s) written, ${summary.orphanSvgs.length} removed.`,
  );
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main().then(
    (code) => {
      process.exitCode = code;
    },
    (error) => {
      console.error(error instanceof Error ? error.message : String(error));
      process.exitCode = 1;
    },
  );
}
