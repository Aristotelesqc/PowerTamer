import { createContext } from 'svelte';
import { writable } from 'svelte/store';
import type { explorationSession } from '../../exploration/admission';

export const modes = ['automatic', 'ask', 'manual'] as const;
export const channels = ['stable', 'dev'] as const;
export const latestStable = () => stableBuilds[0]!;
/** ADR 0027 §5: whether the core can return an installed Dev build to Stable, and why not. */
export const returnStates = ['available', 'checking', 'offline', 'no_stable', 'stable_lacks_developer_mode'] as const;
export type ReturnState = typeof returnStates[number];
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
  /** A Stable release that predates the developer-mode interface. */
  lacksDeveloperMode?: boolean;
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
// Official releases are never dropped from the retained list (ADR 0025 §2).
const stableBuilds: readonly Build[] = [
  { version: '0.1.0', label: 'STABLE-1', published: '2026-12-09T18:00:00Z', channel: 'stable', canInstall: true },
  { version: '0.0.9', label: 'STABLE-0', published: '2026-11-20T18:00:00Z', channel: 'stable', canInstall: true, lacksDeveloperMode: true },
];
const stable = stableBuilds[0]!;
const initialBuild = devBuilds[1]!;
const latest = { stable, dev: devBuilds[0]! };
const key = 'settings.updates';

interface Selection {
  mode: Mode;
  channel: Channel;
  /** ADR 0027: always on while the installed build or the selected channel is Dev. */
  developer: boolean;
  installed: string;
  previous?: string;
  /** Mock stand-in for the core's `can_leave_dev` result. */
  leave: ReturnState;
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

const builds = [...stableBuilds, ...devBuilds];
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
  return channel === 'dev' ? devBuilds : stableBuilds;
}

// ADR 0027 §1: a Dev channel implies developer mode; with the mode off the channel is Stable.
function normalize(selection: Selection): Selection {
  const developer = selection.developer || buildFor(selection.installed)?.channel === 'dev';
  return { ...selection, developer, channel: developer ? selection.channel : 'stable' };
}

const pause = () => new Promise<void>((resolve) => setTimeout(resolve, 500));

export function createUpdates(session: ReturnType<typeof explorationSession>) {
  const selection: Selection = {
    mode: 'ask', channel: initialBuild.channel, developer: true,
    installed: initialBuild.version, previous: devBuilds[2]!.version, leave: 'available',
  };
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
    const { mode, channel, developer, installed, previous, leave } = current;
    const next = normalize({ mode, channel, developer, installed, previous, leave, ...changes });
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

  /** `switching` is the confirmed Dev -> Stable move of ADR 0027 §4, not a downgrade of ADR 0025 §3. */
  async function install(target: Build, download: boolean, switching = false): Promise<void> {
    if (!target.canInstall) {
      publish({ phase: target.incompatible ? 'incompatible' : 'unavailable', target: undefined });
      return;
    }
    if (download && !await stage(target)) return;
    if (closed) return;
    publish({ phase: 'installing', target });
    await pause();
    if (closed) return;
    const returning = !switching && isDowngrade(buildFor(current.installed), target);
    await save({
      installed: target.version,
      previous: current.installed,
      ...(returning ? { mode: 'manual' as const } : {}),
      ...(switching ? { developer: false, channel: 'stable' as const } : {}),
    });
    publish({ phase: 'installed', target: undefined });
  }

  void session.read(key).then((value) => {
    const restored: Partial<Selection> = value ? JSON.parse(value) : {};
    const channel = restored.channel && channels.includes(restored.channel) ? restored.channel : undefined;
    const installed = buildFor(restored.installed)?.version ?? selection.installed;
    const next = normalize({
      mode: restored.mode && modes.includes(restored.mode) ? restored.mode : selection.mode,
      channel: channel ?? buildFor(installed)!.channel,
      developer: value ? restored.developer === true || channel === 'dev' : selection.developer,
      installed,
      previous: buildFor(restored.previous)?.version ?? selection.previous,
      leave: restored.leave && returnStates.includes(restored.leave) ? restored.leave : selection.leave,
    });
    publish({ ...next, ready: true });
  }).catch(() => publish({ phase: 'error' }));

  return {
    subscribe,
    close: () => { closed = true; },
    setMode: (mode: Mode) => action(async () => {
      await save({ mode });
      publish({ phase: 'idle', target: undefined });
    }),
    setDeveloper: (developer: boolean) => action(async () => {
      if (!developer && buildFor(current.installed)?.channel === 'dev') return;
      // On Stable, turning it off also resets the channel and drops any pending Dev update. The
      // installed build and the update mode stay as they are.
      await save({ developer, ...(developer ? {} : { channel: 'stable' as const }) });
      publish({ phase: 'idle', target: undefined });
    }),
    /** Turning developer mode off while on Dev: one confirmed switch to the latest Stable build. */
    leaveDev: () => action(async () => {
      if (buildFor(current.installed)?.channel !== 'dev' || current.leave !== 'available') return;
      await install(latest.stable, true, true);
    }),
    simulateReturn: (leave: ReturnState) => action(async () => {
      await save({ leave });
    }),
    setChannel: (channel: Channel) => action(async () => {
      if (!current.developer) return;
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
    install: (target: Build) => action(async () => {
      if (!current.developer && target !== current.target && target.version !== current.previous) return;
      await install(target, current.phase !== 'confirm' || target !== current.target);
    }),
  };
}

export const [useUpdates, setUpdates] = createContext<ReturnType<typeof createUpdates>>();
