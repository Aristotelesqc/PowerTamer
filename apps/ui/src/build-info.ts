import { version as packageVersion } from '../package.json';
import { displayVersion, type BuildInfo } from './build-identity';

export { displayVersion };
export type { BuildInfo };

/** Shown when no native host answers, such as a plain browser session. */
const fallback: BuildInfo = { version: packageVersion, commit: null, channel: 'local', dirty: false };

let current: BuildInfo = fallback;

export function setBuildInfo(build: BuildInfo | undefined): void {
  current = build ?? fallback;
}

export function buildInfo(): BuildInfo {
  return current;
}
