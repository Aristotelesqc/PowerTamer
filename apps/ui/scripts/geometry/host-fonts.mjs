// Gives a Linux host a font that stands in for one it lacks (#457):
//
//   export "$(node apps/ui/scripts/geometry/host-fonts.mjs <name> [--out-dir <dir>])"
//
// <name> is an entry of `fonts` in harness/hosts.mjs. The archive is checked against its
// recorded SHA-256 before anything reads it. Nothing is installed: the fonts and a fontconfig
// file go to the output folder (target/host-fonts/<name> by default), and the one line on
// stdout, `FONTCONFIG_FILE=<path>`, makes a browser started with it use them. Needs `unzip`.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { HOSTS } from '../../harness/hosts.mjs';

const xml = (value) => String(value).replace(/[&<>"]/g, (char) => `&#${char.charCodeAt(0)};`);

// The folder, one strong substitution per family, then the system's own configuration. The
// binding matters: Chrome refuses a substitute that fontconfig only offers as the closest match.
export function fontConfiguration({ family, replaces }, directory) {
  return [
    '<?xml version="1.0"?>',
    '<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">',
    '<fontconfig>',
    `  <dir>${xml(join(directory, 'fonts'))}</dir>`,
    `  <cachedir>${xml(join(directory, 'cache'))}</cachedir>`,
    ...replaces.flatMap((name) => [
      '  <match target="pattern">',
      `    <test name="family" compare="eq"><string>${xml(name)}</string></test>`,
      `    <edit name="family" mode="assign" binding="strong"><string>${xml(family)}</string></edit>`,
      '  </match>',
    ]),
    // Last, so that its own rule for a generic family such as system-ui does not come first.
    '  <include ignore_missing="yes">/etc/fonts/fonts.conf</include>',
    '</fontconfig>',
    '',
  ].join('\n');
}

export function verified(bytes, sha256) {
  const found = createHash('sha256').update(bytes).digest('hex');
  if (found !== sha256) throw new Error(`The font archive has SHA-256 ${found}, expected ${sha256}`);
  return bytes;
}

async function prepare(name, directory) {
  const font = Object.hasOwn(HOSTS.fonts, name) ? HOSTS.fonts[name] : null;
  if (!font) throw new Error(`Unknown font: ${name}. Known: ${Object.keys(HOSTS.fonts).join(', ')}`);
  const response = await fetch(font.url);
  if (!response.ok) throw new Error(`${font.url}: HTTP ${response.status}`);
  const bytes = verified(Buffer.from(await response.arrayBuffer()), font.sha256);
  mkdirSync(join(directory, 'fonts'), { recursive: true });
  const archive = join(directory, 'archive.zip');
  writeFileSync(archive, bytes);
  // -j: no folder of the archive is recreated, so no entry can leave the output folder.
  execFileSync('unzip', ['-qjo', archive, '*.ttf', '-d', join(directory, 'fonts')]);
  const file = join(directory, 'fonts.conf');
  writeFileSync(file, fontConfiguration(font, directory));
  return file;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [name, flag, value] = process.argv.slice(2);
  if (!name || (flag && (flag !== '--out-dir' || !value))) throw new Error('Usage: host-fonts.mjs <name> [--out-dir <dir>]');
  const repository = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');
  const directory = value ? resolve(value) : join(repository, 'target/host-fonts', name);
  process.stdout.write(`FONTCONFIG_FILE=${await prepare(name, directory)}\n`);
}
