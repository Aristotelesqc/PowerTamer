import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  collectMarkdownFiles,
  diagramHash,
  END_MARKER,
  extractAltText,
  IGNORE_FILE_MARKER,
  IGNORE_NEXT_MARKER,
  REPO_ROOT,
  START_MARKER,
  transformMarkdown,
  withOwnSize,
} from './render.mjs';

const TOOL = fileURLToPath(new URL('./render.mjs', import.meta.url));

/** A Git repository in a temporary folder, removed when `run` ends. */
async function inRepo(files, run) {
  const root = mkdtempSync(path.join(tmpdir(), 'pt-mermaid-test-'));
  try {
    execFileSync('git', ['init', '-q', root]);
    for (const [name, text] of Object.entries(files)) {
      const abs = path.join(root, ...name.split('/'));
      mkdirSync(path.dirname(abs), { recursive: true });
      writeFileSync(abs, text, 'utf8');
    }
    await run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const cli = (args, cwd) => spawnSync(process.execPath, [TOOL, ...args], { cwd, encoding: 'utf8' });

const SAMPLE_FLOW = [
  'flowchart LR',
  '    A["Node A<br/>Line 2"] --> B["Node B"]',
].join('\n');

describe('transformMarkdown', () => {
  it('wraps bare mermaid fences with relative light/dark picture paths and details', () => {
    const input = `# Doc\n\n\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`;
    const hash = diagramHash(SAMPLE_FLOW);
    const { content, diagrams } = transformMarkdown(input, {
      filePosixPath: 'docs/research/example.md',
    });

    assert.equal(diagrams.length, 1);
    assert.equal(diagrams[0].hash, hash);
    assert.ok(content.includes(START_MARKER));
    assert.ok(content.includes(END_MARKER));
    assert.ok(content.includes(`srcset="../.mermaid/${hash}-dark.svg"`));
    assert.ok(content.includes(`src="../.mermaid/${hash}-light.svg"`));
    assert.ok(content.includes('<summary>Mermaid source</summary>'));
    assert.ok(content.includes(SAMPLE_FLOW));

    // Idempotency check
    const second = transformMarkdown(content, {
      filePosixPath: 'docs/research/example.md',
    });
    assert.equal(second.content, content);
  });

  it('computes correct relative paths for root, docs, and nested app files', () => {
    const input = `\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`;
    const hash = diagramHash(SAMPLE_FLOW);

    const rootOut = transformMarkdown(input, { filePosixPath: 'README.md' });
    assert.ok(rootOut.content.includes(`src="docs/.mermaid/${hash}-light.svg"`));

    const docsOut = transformMarkdown(input, { filePosixPath: 'docs/VISION.md' });
    assert.ok(docsOut.content.includes(`src=".mermaid/${hash}-light.svg"`));

    const appOut = transformMarkdown(input, { filePosixPath: 'apps/ui/harness/VISION.md' });
    assert.ok(appOut.content.includes(`src="../../../docs/.mermaid/${hash}-light.svg"`));
  });

  it('updates managed blocks when the author edits Mermaid source inside details', () => {
    const first = transformMarkdown(`\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`, {
      filePosixPath: 'docs/VISION.md',
    });
    const editedSource = SAMPLE_FLOW.replace('Node B', 'Node C');
    const editedDoc = first.content.replace('Node B', 'Node C');

    const refreshed = transformMarkdown(editedDoc, {
      filePosixPath: 'docs/VISION.md',
    });
    const newHash = diagramHash(editedSource);
    assert.ok(refreshed.content.includes(`src=".mermaid/${newHash}-light.svg"`));
    assert.ok(refreshed.content.includes(`srcset=".mermaid/${newHash}-dark.svg"`));
    assert.ok(refreshed.content.includes('Node C'));
  });

  it('does not touch mermaid fences quoted inside an outer markdown fence', () => {
    const input = [
      '````markdown',
      '```mermaid',
      SAMPLE_FLOW,
      '```',
      '````',
      '',
    ].join('\n');

    const { content, diagrams } = transformMarkdown(input, {
      filePosixPath: 'tools/mermaid-render/README.md',
    });
    assert.equal(diagrams.length, 0);
    assert.equal(content, input);
  });

  it('respects single-block and whole-file ignore markers and HTML comments', () => {
    const ignoredBlock = `${IGNORE_NEXT_MARKER}\n\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`;
    const r1 = transformMarkdown(ignoredBlock, { filePosixPath: 'docs/a.md' });
    assert.equal(r1.diagrams.length, 0);
    assert.equal(r1.content, ignoredBlock);

    const ignoredFile = `${IGNORE_FILE_MARKER}\n\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`;
    const r2 = transformMarkdown(ignoredFile, { filePosixPath: 'docs/b.md' });
    assert.equal(r2.diagrams.length, 0);
    assert.equal(r2.content, ignoredFile);

    const commented = `<!--\n\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n-->\n`;
    const r3 = transformMarkdown(commented, { filePosixPath: 'docs/c.md' });
    assert.equal(r3.diagrams.length, 0);
    assert.equal(r3.content, commented);
  });

  it('extracts and escapes accTitle or front-matter title into img alt', () => {
    assert.equal(extractAltText('flowchart LR\n  accTitle: System "A" & <B>\n  A --> B'), 'System "A" & <B>');
    assert.equal(extractAltText('---\ntitle: "Decision Flow"\n---\nflowchart LR\n  A --> B'), 'Decision Flow');
    assert.equal(extractAltText(SAMPLE_FLOW), 'Mermaid diagram');

    const input = '```mermaid\nflowchart LR\n  accTitle: System "A" & <B>\n  A --> B\n```\n';
    const { content } = transformMarkdown(input, { filePosixPath: 'docs/a.md' });
    assert.ok(content.includes('alt="System &quot;A&quot; &amp; &lt;B&gt;"'));
  });

  it('preserves CRLF line endings while keeping identical content hashes', () => {
    const lf = `\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n`;
    const crlf = lf.replace(/\n/g, '\r\n');
    const outLf = transformMarkdown(lf, { filePosixPath: 'docs/a.md' });
    const outCrlf = transformMarkdown(crlf, { filePosixPath: 'docs/a.md' });

    assert.equal(outLf.diagrams[0].hash, outCrlf.diagrams[0].hash);
    assert.ok(outCrlf.content.includes('\r\n'));
    assert.equal(outCrlf.content.replace(/\r\n/g, '\n'), outLf.content);
  });

  it('refuses a mermaid fence that it cannot wrap, instead of skipping it', () => {
    const fence = ['```mermaid', 'flowchart LR', '  A --> B', '```'];
    const at = (prefix, first = prefix) =>
      ['text', '', ...fence.map((line, i) => (i === 0 ? first : prefix) + line), ''].join('\n');
    for (const input of [at('  '), at('    '), at('\t'), at('> '), at('  ', '- '), at('   ', '1. ')]) {
      assert.throws(
        () => transformMarkdown(input, { filePosixPath: 'docs/a.md' }),
        /docs\/a\.md:3: .*start of a line/,
        input,
      );
      const ignored = input.replace('text', IGNORE_FILE_MARKER);
      assert.equal(transformMarkdown(ignored, { filePosixPath: 'docs/a.md' }).content, ignored);
    }
    const ignoredNext = at('> ').replace('text', IGNORE_NEXT_MARKER);
    assert.equal(
      transformMarkdown(ignoredNext, { filePosixPath: 'docs/a.md' }).content,
      ignoredNext,
    );
    const inline = 'Write ```mermaid at the start of a line, or > in a quote.\n';
    assert.equal(transformMarkdown(inline, { filePosixPath: 'docs/a.md' }).content, inline);
  });

  it('reads fences in lists and quotes, so that they hide no diagram and their examples are left alone', () => {
    const diagram = ['```mermaid', SAMPLE_FLOW, '```', ''].join('\n');
    const count = (text) => transformMarkdown(text, { filePosixPath: 'docs/a.md' }).diagrams.length;
    assert.equal(count(`- \`\`\`sh\n  echo hi\n  \`\`\`\n\n${diagram}`), 1);
    assert.equal(count(`> ~~~\n> text\n> ~~~\n\n${diagram}`), 1);
    const later = '- ```sh\n  ls\n  ```\n';
    assert.equal(count(`  \`\`\`sh\n  ls\n\`\`\`\n\n${diagram}\n${later}`), 1);
    assert.equal(count(`- \`\`\`sh\n  never closed\n\n${diagram}\n${later}`), 1);
    assert.equal(count('- ````markdown\n  ```mermaid\n  flowchart LR\n  ```\n  ````\n'), 0);
  });

  it('never eats the text after a block whose end marker was lost', () => {
    const block = ['```mermaid', SAMPLE_FLOW, '```'].join('\n');
    const { content } = transformMarkdown(`${block}\n\nKeep me.\n\n${block}\n`, {
      filePosixPath: 'docs/a.md',
    });
    assert.throws(
      () => transformMarkdown(content.replace(END_MARKER, ''), { filePosixPath: 'docs/a.md' }),
      /Unclosed .* at docs\/a\.md:1/,
    );
  });

  it('ends the block with a blank line, so that text right after it is still Markdown', () => {
    const { content } = transformMarkdown(`\`\`\`mermaid\n${SAMPLE_FLOW}\n\`\`\`\n## Next\n`, {
      filePosixPath: 'docs/a.md',
    });
    assert.ok(content.endsWith(`</details>\n\n${END_MARKER}\n## Next\n`), content);
  });

  it('leaves a file without a diagram as it is, mixed line endings included', () => {
    const input = 'one\r\ntwo\n';
    assert.equal(transformMarkdown(input, { filePosixPath: 'docs/a.md' }).content, input);
  });

  it('throws on an unclosed managed block marker', () => {
    assert.throws(
      () =>
        transformMarkdown(`${START_MARKER}\n<picture></picture>\n`, {
          filePosixPath: 'docs/broken.md',
        }),
      /Unclosed/,
    );
  });
});

describe('withOwnSize', () => {
  it('gives the picture the size of its drawing and rejects one without a viewBox', () => {
    assert.equal(
      withOwnSize('<svg id="a" viewBox="0 0 442 1945.5" width="100%" style="max-width:442px"><g/></svg>'),
      '<svg id="a" viewBox="0 0 442 1945.5" width="442" height="1945.5"><g/></svg>',
    );
    assert.throws(() => withOwnSize('<svg width="100%"></svg>'), /viewBox/);
  });
});

describe('collectMarkdownFiles', () => {
  it('takes what Git tracks or would add, without research reports and vendored references', () =>
    inRepo(
      {
        '.gitignore': '/.claude-runs/\n',
        '.claude-runs/report.md': 'x',
        'README.md': 'x',
        'docs/é vision.md': 'x',
        'docs/gone.md': 'x',
        'docs/research/2026-01-01-topic.md': 'x',
        'docs/references/winui3/a.md': 'x',
        'docs/notes.txt': 'x',
      },
      (root) => {
        execFileSync('git', ['-C', root, 'add', 'README.md', 'docs/gone.md']);
        rmSync(path.join(root, 'docs', 'gone.md'));
        assert.deepEqual(collectMarkdownFiles(root), ['README.md', 'docs/é vision.md']);
      },
    ));
});

describe('the command, with Mermaid v13', () => {
  const doc = (label) =>
    [
      '# Vision',
      '',
      '```mermaid',
      'flowchart LR',
      '    accTitle: Recovery',
      '    Own["Ownership &<br/>Recovery"] -.->|"fault"| Recover["' + label + '"]',
      '```',
      '',
    ].join('\n');
  const report = doc('As the model wrote it');

  it('looks at this repository whatever folder it is started from', () => {
    const top = execFileSync('git', ['rev-parse', '--show-toplevel'], { cwd: path.dirname(TOOL), encoding: 'utf8' });
    assert.equal(path.resolve(REPO_ROOT), path.resolve(top.trim()));
    // npm runs the scripts of package.json from the folder of the tool.
    const run = cli(['--check'], path.dirname(TOOL));
    const count = /\((\d+) diagram/.exec(run.stdout + run.stderr);
    assert.ok(count && Number(count[1]) > 0, run.stdout + run.stderr);
  });

  it('renders, then the check passes; every kind of drift fails it and the same command repairs it', () =>
    inRepo({ 'docs/vision.md': doc('Fail safe'), 'docs/research/2026-01-01-topic.md': report }, (root) => {
      const md = path.join(root, 'docs', 'vision.md');
      const out = path.join(root, 'docs', '.mermaid');
      const pictures = () => readdirSync(out).sort();
      const check = () => cli(['--root', root, '--check']);
      const render = () => assert.equal(cli(['--root', root]).status, 0);
      const drift = (what, change) => {
        change();
        const failed = check();
        assert.equal(failed.status, 1, what);
        assert.match(failed.stderr, /npm ci --ignore-scripts --prefix tools\/mermaid-render/);
        assert.match(failed.stderr, /npm --prefix tools\/mermaid-render run render/);
        render();
        assert.equal(check().status, 0, what);
        assert.equal(pictures().length, 2, what);
      };

      drift('never rendered', () => {});
      const [dark, light] = pictures().map((name) => readFileSync(path.join(out, name), 'utf8'));
      assert.notEqual(light, dark);
      for (const svg of [light, dark]) {
        assert.match(svg, /^<svg [^>]*width="\d+(\.\d+)?" height="\d+(\.\d+)?"/);
        assert.ok(!svg.includes('var(--'), 'literal colors, since the picture is on its own');
        assert.ok(!/<(script|foreignObject)|@import/.test(svg));
      }
      assert.ok(readFileSync(md, 'utf8').includes('alt="Recovery"'));

      const first = () => path.join(out, pictures()[0]);
      drift('damaged picture', () => writeFileSync(first(), '<svg/>\n', 'utf8'));
      drift('missing picture', () => rmSync(first()));
      drift('orphan picture', () => writeFileSync(path.join(out, 'old-light.svg'), light, 'utf8'));
      const before = pictures();
      drift('edited source', () =>
        writeFileSync(md, readFileSync(md, 'utf8').replace('Fail safe', 'Safe fallback'), 'utf8'));
      assert.ok(!pictures().some((name) => before.includes(name)), 'the old pictures are gone');

      assert.equal(
        readFileSync(path.join(root, 'docs', 'research', '2026-01-01-topic.md'), 'utf8'),
        report,
      );
    }));

  it('names the file and the line of a diagram that Mermaid refuses', () =>
    inRepo({ 'a.md': '\n```mermaid\nflowchart LR\n  A -->\n```\n' }, (root) => {
      const run = cli(['--root', root]);
      assert.equal(run.status, 1);
      assert.match(run.stderr, /a\.md:2/);
    }));
});
