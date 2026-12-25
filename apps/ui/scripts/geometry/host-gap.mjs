// How far another host's results agree with the reference's (#457):
//
//   node apps/ui/scripts/geometry/host-gap.mjs <name>=<dir> <name>=<dir>... [--out <file.md>] [--json <file.json>]
//
// Each <dir> is the output folder of one `run-contracts.mjs` run of the same revision; the first
// one is the reference. Three questions, from what the contracts already measured:
//
// - does each contract give the same verdict, with the same checks (digest.mjs's comparison)?
// - are the measured elements the same size? A height that differs is mostly text that wraps
//   elsewhere, and a width that differs is mostly the text itself;
// - which fonts drew the pages?
//
// Measured facts only: no cause is inferred. Exit code 0 whatever the differences.

import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { HOSTS } from '../../harness/hosts.mjs';
import { compare } from './report-digest.mjs';

// Sizes that differ by less than this are the same: the core's own rounding tolerance.
const SAME_PX = 0.5;

// Every measured element of the reports, by scenario, state and subject. A member of a group is
// known by its position, so groups of different lengths are not paired.
export function boxesOf(reports) {
  const boxes = new Map();
  for (const { scenario, snapshots } of reports) {
    for (const { state, subjects = {}, groups = {} } of snapshots ?? []) {
      for (const [name, { rect }] of Object.entries(subjects)) boxes.set(JSON.stringify([scenario, state, name]), rect);
      for (const [name, members] of Object.entries(groups)) {
        members.forEach(({ rect }, index) => boxes.set(JSON.stringify([scenario, state, name, `${index + 1} of ${members.length}`]), rect));
      }
    }
  }
  return boxes;
}

export function compareBoxes(reference, host) {
  const a = boxesOf(reference);
  const b = boxesOf(host);
  const result = { paired: 0, unpaired: 0, width: { differ: 0, max: 0 }, height: { differ: 0, max: 0 }, same: 0, reflowed: [] };
  for (const [key, one] of a) {
    const two = b.get(key);
    if (!two) {
      result.unpaired += 1;
      continue;
    }
    result.paired += 1;
    let same = true;
    for (const side of ['width', 'height']) {
      const gap = Math.round(Math.abs(one[side] - two[side]) * 100) / 100;
      if (gap < SAME_PX) continue;
      same = false;
      result[side].differ += 1;
      result[side].max = Math.max(result[side].max, gap);
      if (side === 'height') result.reflowed.push({ element: JSON.parse(key).join(' / '), reference: one.height, host: two.height });
    }
    if (same) result.same += 1;
  }
  for (const key of b.keys()) if (!a.has(key)) result.unpaired += 1;
  return result;
}

const ofContract = (run, name) => run.reports.filter(({ contract }) => contract === name);
const verdict = (run) => (run ? run.status : 'not run');

// One entry per contract: `agrees` when both hosts give the same verdict and every check the
// same status, and neither contract threw, since it then stopped measuring. A shift that
// differs inside a check that passes on both is counted, not judged.
export function gap(reference, host) {
  const names = [...new Set([...reference.runs, ...host.runs].map(({ name }) => name))];
  return names.map((name) => {
    const left = reference.runs.find((run) => run.name === name);
    const right = host.runs.find((run) => run.name === name);
    const reports = [ofContract(reference, name), ofContract(host, name)];
    const { matched, differences } = compare(...reports);
    const shifts = differences.filter(({ difference }) => difference === 'measurement');
    const judged = differences.filter(({ difference }) => difference !== 'measurement');
    const agrees = verdict(left) === verdict(right) && judged.length === 0 && !left?.error && !right?.error;
    return {
      name, reference: verdict(left), host: verdict(right), agrees, advisory: right?.advisory === true,
      checks: matched, shifts: shifts.length,
      differences: judged,
      // What the host said where the two disagree, so the cause can be looked up.
      failure: agrees ? null
        : { reference: [left?.error, ...(left?.summary ?? [])].filter(Boolean), host: [right?.error, ...(right?.summary ?? [])].filter(Boolean) },
      boxes: compareBoxes(...reports),
    };
  });
}

export function pageGap(reference, host, pages) {
  return Object.entries(pages).map(([page, pattern]) => {
    const measured = [reference, host].map(({ reports }) => reports.filter(({ scenario }) => new RegExp(pattern).test(scenario)));
    const { matched, differences } = compare(...measured);
    return {
      page, scenarios: measured[0].length, checks: matched,
      differences: differences.filter(({ difference }) => difference !== 'measurement').length,
      boxes: compareBoxes(...measured),
    };
  });
}

const cell = (value) => String(value).replaceAll('|', '\\|').replace(/\s+/g, ' ');
const share = ({ same, paired, unpaired }) => (paired ? `${same} of ${paired} (${Math.floor((same / paired) * 100)} %)` : 'none paired')
  + (unpaired ? `, ${unpaired} on one host only` : '');
const side = ({ differ, max }) => (differ ? `${differ}, up to ${max} px` : '0');
const table = (head, rows) => [head, head.map(() => '---'), ...rows].map((row) => `| ${row.map(cell).join(' | ')} |`).join('\n');

const px = (value) => Math.round(value * 100) / 100;

// Where the height changed most, which is where to look for a text that wraps elsewhere. The same
// change is often measured many times (a card, its group, another scenario): it takes one line.
function reflows({ reflowed }, limit = 12) {
  const changes = new Map();
  for (const { element, reference, host } of reflowed) {
    const sizes = `${px(reference)}, then ${px(host)} px`;
    const change = changes.get(sizes) ?? { sizes, by: Math.abs(host - reference), elements: [] };
    change.elements.push(element);
    changes.set(sizes, change);
  }
  const worst = [...changes.values()].sort((a, b) => b.by - a.by);
  return worst.slice(0, limit)
    .map(({ sizes, elements }) => `- ${cell(elements[0])}${elements.length > 1 ? ` and ${elements.length - 1} more` : ''}: ${sizes}`)
    .concat(worst.length > limit ? [`- and ${worst.length - limit} smaller changes`] : []);
}

// The contracts by the fonts that drew their pages.
function fontLines(run) {
  const groups = new Map();
  for (const { name, fonts } of run.runs) {
    if (fonts) groups.set(fonts.join(', '), [...(groups.get(fonts.join(', ')) ?? []), name]);
  }
  return [...groups].map(([fonts, names]) => `- ${cell(fonts) || 'no text'}: ${names.join(', ')}`);
}

const fontsOf = (run) => {
  const fonts = new Set(run.runs.flatMap((one) => one.fonts ?? []));
  return fonts.size ? [...fonts].join(', ') : 'unknown';
};

export function formatGap(reference, hosts, pages) {
  const lines = [
    table(['Host', 'System', 'Chrome', 'Fonts drawn', 'Contracts that agree', 'Elements of the same size', 'Time'], [reference, ...hosts].map((run) => {
      const rows = run === reference ? null : gap(reference, run);
      return [run.name, run.platform, run.browser, fontsOf(run),
        rows ? `${rows.filter(({ agrees }) => agrees).length} of ${rows.length}` : 'reference',
        rows ? share(compareBoxes(reference.reports, run.reports)) : 'reference',
        `${Math.round(run.runs.reduce((total, { seconds }) => total + seconds, 0))} s`];
    })),
  ];
  for (const run of [reference, ...hosts]) lines.push('', `Fonts drawn on ${run.name}, the most used first:`, '', ...fontLines(run));
  for (const host of hosts) {
    const rows = gap(reference, host);
    lines.push('', `### ${host.name} against ${reference.name}`, '',
      table(['Page', 'Scenarios', 'Checks', 'Checks that differ', 'Same size', 'Other width', 'Other height'], pageGap(reference, host, pages)
        .map(({ page, scenarios, checks, differences, boxes }) => [page, scenarios, checks, differences, share(boxes), side(boxes.width), side(boxes.height)])),
      '',
      table(['Contract', 'Agrees', reference.name, host.name, 'Checks', 'Checks that differ', 'Same size', 'Other width', 'Other height'], rows
        .map(({ name, agrees, advisory, reference: left, host: right, checks, differences, boxes }) => [
          name, agrees ? 'yes' : advisory ? 'no, advisory' : '**no**', left, right, checks, differences.length, share(boxes), side(boxes.width), side(boxes.height)])));
    const moved = reflows(compareBoxes(reference.reports, host.reports));
    if (moved.length) lines.push('', 'Largest differences of height:', '', ...moved);
    for (const { name, agrees, differences, failure } of rows) {
      if (agrees) continue;
      lines.push('', `**${name}**`, '');
      for (const which of ['reference', 'host']) {
        for (const text of failure?.[which].slice(0, 5) ?? []) lines.push(`- ${which === 'host' ? host.name : reference.name}: ${cell(text).slice(0, 400)}`);
      }
      for (const { scenario, invariant, difference, left, right } of differences.slice(0, 10)) {
        lines.push(`- ${scenario} ${invariant}: ${difference === 'status' ? `${left}, then ${right}` : difference}`);
      }
      if (differences.length > 10) lines.push(`- and ${differences.length - 10} more`);
    }
  }
  return `${lines.join('\n')}\n`;
}

function read(argument) {
  const [, name, directory] = /^([\w.-]+)=(.+)$/.exec(argument) ?? [];
  if (!name) throw new Error(`Not a run: ${argument}. Write <name>=<dir>.`);
  const json = (file) => JSON.parse(readFileSync(join(directory, file), 'utf8'));
  const { browser, platform, runs } = json('run-summary.json');
  return { name, browser, platform, runs, reports: json('geometry-report.json').reports };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const files = {};
  const runs = [];
  for (let argv = process.argv.slice(2); argv.length; argv = argv.slice(1)) {
    if (argv[0] === '--out' || argv[0] === '--json') {
      files[argv[0].slice(2)] = argv[1];
      argv = argv.slice(1);
    } else runs.push(read(argv[0]));
  }
  if (runs.length < 2) throw new Error('Usage: host-gap.mjs <name>=<dir> <name>=<dir>... [--out <file.md>] [--json <file.json>]');
  const [reference, ...hosts] = runs;
  const text = formatGap(reference, hosts, HOSTS.pages);
  process.stdout.write(text);
  if (files.out) appendFileSync(files.out, text);
  if (files.json) {
    writeFileSync(files.json, JSON.stringify({
      schema: 'ui-host-gap/1', reference: reference.name,
      hosts: hosts.map((host) => ({ name: host.name, contracts: gap(reference, host), pages: pageGap(reference, host, HOSTS.pages) })),
    }, null, 2));
  }
}
