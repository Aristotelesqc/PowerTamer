import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';

import {
  diagramHash,
  END_MARKER,
  extractAltText,
  IGNORE_FILE_MARKER,
  IGNORE_NEXT_MARKER,
  START_MARKER,
  syncRepo,
  transformMarkdown,
} from './render.mjs';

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

describe('syncRepo with Mermaid v13', () => {
  it('renders real light and dark SVGs, passes --check, and prunes orphans on edit', async () => {
    const tmp = mkdtempSync(path.join(tmpdir(), 'pt-mermaid-test-'));
    try {
      mkdirSync(path.join(tmp, 'docs'), { recursive: true });
      const docPath = path.join(tmp, 'docs', 'VISION.md');
      const sourceV1 = [
        'flowchart LR',
        '    subgraph Foundation["Rust Core"]',
        '        Own["Ownership &<br/>Recovery"]',
        '    end',
        '    Own -.->|"fault"| Recover["Fail Safe"]',
      ].join('\n');
      writeFileSync(docPath, `# Vision\n\n\`\`\`mermaid\n${sourceV1}\n\`\`\`\n`, 'utf8');

      // 1. Initial check must fail (needs rendering)
      const checkBefore = await syncRepo({ rootDir: tmp, check: true });
      assert.equal(checkBefore.changed, true);
      assert.equal(checkBefore.mdUpdates.length, 1);
      assert.equal(checkBefore.svgWrites.length, 2);

      // 2. Render
      const firstRun = await syncRepo({ rootDir: tmp });
      assert.equal(firstRun.changed, true);
      assert.equal(firstRun.diagramCount, 1);
      assert.equal(firstRun.svgWrites.length, 2);

      const hashV1 = diagramHash(sourceV1);
      const lightPathV1 = path.join(tmp, 'docs', '.mermaid', `${hashV1}-light.svg`);
      const darkPathV1 = path.join(tmp, 'docs', '.mermaid', `${hashV1}-dark.svg`);
      assert.ok(existsSync(lightPathV1));
      assert.ok(existsSync(darkPathV1));

      const lightSvg = readFileSync(lightPathV1, 'utf8');
      const darkSvg = readFileSync(darkPathV1, 'utf8');
      assert.ok(lightSvg.includes('<svg'));
      assert.ok(darkSvg.includes('<svg'));
      assert.notEqual(lightSvg, darkSvg, 'light and dark SVGs must use distinct themes');
      assert.ok(!lightSvg.includes('var(--'), 'light SVG should use literal colors (cssVariables: false)');
      assert.ok(!darkSvg.includes('var(--'), 'dark SVG should use literal colors (cssVariables: false)');

      // 3. Check must now pass cleanly
      const checkAfter = await syncRepo({ rootDir: tmp, check: true });
      assert.equal(checkAfter.changed, false);

      // 4. Edit Mermaid source directly inside <details> and re-run
      const updatedDoc = readFileSync(docPath, 'utf8').replace('Fail Safe', 'Safe Fallback');
      writeFileSync(docPath, updatedDoc, 'utf8');

      const secondRun = await syncRepo({ rootDir: tmp });
      assert.equal(secondRun.changed, true);
      assert.equal(secondRun.svgWrites.length, 2);
      assert.equal(secondRun.orphanSvgs.length, 2);
      assert.equal(existsSync(lightPathV1), false, 'old light SVG should be pruned');
      assert.equal(existsSync(darkPathV1), false, 'old dark SVG should be pruned');

      // 5. Final check passes
      const finalCheck = await syncRepo({ rootDir: tmp, check: true });
      assert.equal(finalCheck.changed, false);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
