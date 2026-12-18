// Dev server only (#324): the commit the workbench is inspecting, for RenderRail's
// "Copy context". `apply: 'serve'` keeps it out of `vite build`. Read on each request,
// so a commit made while the server runs is reported. Without git, both fields are null.
import { execFileSync } from 'node:child_process';
import type { Plugin } from 'vite';

export function devRevision(): Plugin {
  return {
    name: 'renderrail-dev-revision',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use('/__renderrail/revision', (_request, response) => {
        const git = (...args: string[]): string | null => {
          try {
            return execFileSync('git', args, { cwd: server.config.root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
          } catch {
            return null;
          }
        };
        const commit = git('rev-parse', 'HEAD');
        const changes = commit === null ? null : git('--no-optional-locks', 'status', '--porcelain', '--untracked-files=no');
        response.setHeader('Content-Type', 'application/json');
        response.setHeader('Cache-Control', 'no-store');
        response.end(JSON.stringify({ commit, dirty: changes === null ? null : changes.length > 0 }));
      });
    },
  };
}
