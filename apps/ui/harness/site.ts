// RenderRail browser preview site (#455): `vite build --mode renderrail` builds the
// workbench, the lab, the primitive preview and the settings fixture on the simulated
// core, for GitHub Pages. It is a browser preview: browser rendering on simulated data,
// never native evidence (the 1:1 reference is the app's own webview, #333). The
// production build (`vite build`) is unchanged and still emits no harness code.
import { execFileSync } from 'node:child_process';
import type { Plugin } from 'vite';

export const SITE_MODE = 'renderrail';

// GitHub Pages serves a project site under /<repository>/; another host can set its own.
export const siteBase = (env: Record<string, string | undefined>): string => {
  const base = env.PT_RENDERRAIL_BASE ?? '/PowerTamer/';
  if (!/^\/([A-Za-z0-9._-]+\/)*$/.test(base)) throw new Error(`PT_RENDERRAIL_BASE must be an absolute path ending in "/": ${base}`);
  return base;
};

// The pages the site builds, relative to apps/ui. Each keeps its own stylesheet.
export const SITE_PAGES = {
  workbench: 'harness/index.html',
  lab: 'harness/lab.html',
  primitives: 'harness/primitives.html',
  settings: 'scripts/fixtures/settings-pages.html',
} as const;

// The commit the site was built from, for RenderRail's "Copy context" (the dev server
// answers this at /__renderrail/revision instead). CI gives it in GITHUB_SHA.
export function siteRevision(env: Record<string, string | undefined>, cwd: string): { commit: string | null; dirty: boolean | null } {
  if (env.GITHUB_SHA) return { commit: env.GITHUB_SHA, dirty: false };
  const git = (...args: string[]): string | null => {
    try {
      return execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    } catch {
      return null;
    }
  };
  const commit = git('rev-parse', 'HEAD');
  const changes = commit === null ? null : git('--no-optional-locks', 'status', '--porcelain', '--untracked-files=no');
  return { commit, dirty: changes === null ? null : changes.length > 0 };
}

// The site's root page sends the visitor to the workbench. No script, so no CSP question.
export function siteRoot(): Plugin {
  return {
    name: 'renderrail-site-root',
    apply: 'build',
    generateBundle() {
      this.emitFile({
        type: 'asset',
        fileName: 'index.html',
        source: [
          '<!doctype html>',
          '<html lang="en">',
          '<head><meta charset="utf-8"><title>RenderRail browser preview</title>',
          '<meta http-equiv="refresh" content="0; url=harness/"></head>',
          '<body><p><a href="harness/">RenderRail browser preview</a></p></body>',
          '</html>',
          '',
        ].join('\n'),
      });
      // GitHub Pages would otherwise run Jekyll, which drops files and folders starting with "_".
      this.emitFile({ type: 'asset', fileName: '.nojekyll', source: '' });
    },
  };
}
