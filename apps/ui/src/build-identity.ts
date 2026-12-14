export type BuildChannel = 'local' | 'pr' | 'dev' | 'stable';

/** Identity of the running build, resolved at compile time by the native host (ADR 0009). */
export interface BuildInfo {
  version: string;
  commit: string | null;
  channel: BuildChannel;
  dirty: boolean;
}

/** The version without the `+<commit>` metadata that the commit row already shows. */
export function displayVersion(build: BuildInfo): string {
  const metadata = build.commit ? `+${build.commit}` : undefined;
  return metadata && build.version.endsWith(metadata) ? build.version.slice(0, -metadata.length) : build.version;
}
