import { createContext } from 'svelte';
import { writable } from 'svelte/store';
import type { explorationSession } from '../../exploration/admission';

export const modes = ['automatic', 'ask', 'manual'] as const;
export const channels = ['stable', 'dev'] as const;
type Mode = typeof modes[number];
type Channel = typeof channels[number];

interface Build {
  version: string;
  label: string;
  published: string;
  channel: Channel;
  canInstall: boolean;
  incompatible?: boolean;
  verification?: 'rejected';
}

const devBuilds: readonly Build[] = Array.from({ length: 10 }, (_, i) => ({
  version: '0.0.0-dev.' + (210 - i),
  label: 'UI-' + (210 - i),
  // Include a retained build published after its higher-precedence successor.
  published: i === 2 ? '2026-12-11T19:00:00Z' : '2026-12-' + (12 - i).toString().padStart(2, '0') + 'T18:00:00Z',
  channel: 'dev',
  canInstall: i !== 6 && i !== 9,
  incompatible: i === 6,
  verification: i === 8 ? 'rejected' : undefined,
}));
const stable: Build = {
  version: '0.1.0', label: 'STABLE-1', published: '2026-12-09T18:00:00Z',
  channel: 'stable', canInstall: true,
};
const initialBuild = devBuilds[1]!;
const latest = { stable, dev: devBuilds[0]! };
const key = 'settings.updates';

interface Selection {
  mode: Mode;
  channel: Channel;
  installed: string;
  previous?: string;
}

type Phase = 'idle' | 'checking' | 'current' | 'downloading' | 'verifying' | 'confirm' | 'manual-ready' |
  'installing' | 'installed' | 'error' | 'verification-error' | 'incompatible' | 'unavailable';

export const phases = ['idle', 'checking', 'current', 'downloading', 'verifying', 'confirm', 'manual-ready',
  'installing', 'installed', 'error', 'verification-error', 'incompatible', 'unavailable'] as const satisfies readonly Phase[];

interface State extends Selection {
  ready: boolean;
  phase: Phase;
  target?: Build;
}

const builds = [stable, ...devBuilds];
export function buildFor(version: string | undefined): Build | undefined {
  return builds.find((build) => build.version === version);
}

function precedence(version: string): number[] {
  // The mock uses only stable releases and ADR 0009's dev.<count> prereleases.
  const [release, devCount] = version.split('+', 1)[0]!.split('-dev.');
  return [...release!.split('.').map(Number), devCount === undefined ? Infinity : Number(devCount)];
}

function compareVersions(left: string, right: string): number {
  const leftParts = precedence(left);
  const rightParts = precedence(right);
  const different = leftParts.findIndex((part, index) => part !== rightParts[index]);
  return different === -1 ? 0 : leftParts[different]! - rightParts[different]!;
}

export function isDowngrade(current: Build | undefined, target: Build): boolean {
  return current !== undefined && compareVersions(target.version, current.version) < 0;
}

export function retainedBuilds(channel: Channel): readonly Build[] {
  return channel === 'dev' ? devBuilds : [];
}

const pause = () => new Promise<void>((resolve) => setTimeout(resolve, 500));

export function createUpdates(session: ReturnType<typeof explorationSession>) {
  const selection: Selection = { mode: 'ask', channel: 'stable', installed: initialBuild.version, previous: devBuilds[2]!.version };
  let current: State = { ...selection, ready: false, phase: 'idle' };
  const { subscribe, set } = writable(current);
  let closed = false;
  let inFlight = false;

  function publish(next: Partial<State>): void {
    if (closed) return;
    current = { ...current, ...next };
    set(current);
  }

  async function save(changes: Partial<Selection>): Promise<void> {
    const { mode, channel, installed, previous } = current;
    const next = { mode, channel, installed, previous, ...changes };
    await session.write(key, JSON.stringify(next));
    publish(next);
  }

  async function action(run: () => Promise<void>): Promise<void> {
    if (!current.ready || inFlight || closed) return;
    inFlight = true;
    try {
      await run();
    } catch {
      publish({ phase: 'error', target: undefined });
    } finally {
      inFlight = false;
    }
  }

  async function stage(target: Build): Promise<boolean> {
    publish({ phase: 'downloading', target });
    await pause();
    if (closed) return false;
    publish({ phase: 'verifying' });
    await pause();
    if (closed) return false;
    if (target.verification === 'rejected') {
      publish({ phase: 'verification-error', target: undefined });
      return false;
    }
    return true;
  }

  async function install(target: Build, download: boolean): Promise<void> {
    if (!target.canInstall) {
      publish({ phase: target.incompatible ? 'incompatible' : 'unavailable', target: undefined });
      return;
    }
    if (download && !await stage(target)) return;
    if (closed) return;
    publish({ phase: 'installing', target });
    await pause();
    if (closed) return;
    const returning = isDowngrade(buildFor(current.installed), target);
    await save({ installed: target.version, previous: current.installed, ...(returning ? { mode: 'manual' as const } : {}) });
    publish({ phase: 'installed', target: undefined });
  }

  void session.read(key).then((value) => {
    const restored: Partial<Selection> = value ? JSON.parse(value) : {};
    publish({
      mode: restored.mode && modes.includes(restored.mode) ? restored.mode : selection.mode,
      channel: restored.channel && channels.includes(restored.channel) ? restored.channel : selection.channel,
      installed: buildFor(restored.installed)?.version ?? selection.installed,
      previous: buildFor(restored.previous)?.version ?? selection.previous,
      ready: true,
    });
  }).catch(() => publish({ phase: 'error' }));

  return {
    subscribe,
    close: () => { closed = true; },
    setMode: (mode: Mode) => action(async () => {
      await save({ mode });
      publish({ phase: 'idle', target: undefined });
    }),
    setChannel: (channel: Channel) => action(async () => {
      await save({ channel });
      publish({ phase: 'idle', target: undefined });
    }),
    check: () => action(async () => {
      publish({ phase: 'checking', target: undefined });
      await pause();
      if (closed) return;
      const target = latest[current.channel];
      if (target.version === current.installed) {
        publish({ phase: 'current' });
      } else if (current.mode === 'manual') {
        publish({ phase: 'manual-ready', target });
      } else {
        if (!await stage(target) || closed) return;
        // Automatic mode only advances within the installed channel.
        const installed = buildFor(current.installed);
        if (current.mode === 'automatic' && installed?.channel === target.channel &&
            compareVersions(target.version, installed.version) > 0) {
          await install(target, false);
        } else {
          publish({ phase: 'confirm' });
        }
      }
    }),
    install: (target: Build) => action(() => install(target, current.phase !== 'confirm' || target !== current.target)),
  };
}

export const [useUpdates, setUpdates] = createContext<ReturnType<typeof createUpdates>>();
