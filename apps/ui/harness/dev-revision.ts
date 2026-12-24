// Dev server only (#324): the commit the workbench is inspecting, for RenderRail's
// "Copy context". `apply: 'serve'` keeps it out of `vite build`. Read on each request,
// so a commit made while the server runs is reported. Without git, both fields are null.
import { execFileSync } from 'node:child_process';
import type { Plugin } from 'vite';

// The commit the working tree is at, and whether tracked files differ from it.
export function readRevision(cwd: string): { commit: string | null; dirty: boolean | null } {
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

export function devRevision(): Plugin {
  return {
    name: 'renderrail-dev-revision',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use('/__renderrail/revision', (_request, response) => {
        response.setHeader('Content-Type', 'application/json');
        response.setHeader('Cache-Control', 'no-store');
        response.end(JSON.stringify(readRevision(server.config.root)));
      });
    },
  };
}
