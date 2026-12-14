import { version as packageVersion } from '../package.json';

export type BuildChannel = 'local' | 'pr' | 'dev' | 'stable';

/** Identity of the running build, resolved at compile time by the native host (ADR 0009). */
export interface BuildInfo {
  version: string;
  commit: string | null;
  channel: BuildChannel;
  dirty: boolean;
}

/** Shown when no native host answers, such as a plain browser session. */
const fallback: BuildInfo = { version: packageVersion, commit: null, channel: 'local', dirty: false };

let current: BuildInfo = fallback;

export function setBuildInfo(build: BuildInfo | undefined): void {
  current = build ?? fallback;
}

export function buildInfo(): BuildInfo {
  return current;
}

/** The version without the `+<commit>` metadata that the commit row already shows. */
export function displayVersion(build: BuildInfo): string {
  const metadata = build.commit ? `+${build.commit}` : undefined;
  return metadata && build.version.endsWith(metadata) ? build.version.slice(0, -metadata.length) : build.version;
}
