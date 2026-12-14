export interface AccentRamp {
  accent: string;
  light1: string;
  light2: string;
  light3: string;
  dark1: string;
  dark2: string;
}

export interface ShellState {
  build?: import('./build-info').BuildInfo;
  language: string;
  mica: boolean;
  mock_launch?: boolean;
  mock_profile?: 'conformance' | 'exploratory';
  accent: AccentRamp | null;
}

export function createShellReader(
  read: () => Promise<ShellState>,
  applyAccent: (ramp: AccentRamp) => void,
): () => Promise<ShellState> {
  let latestRequest = 0;
  let latestApplied = 0;

  return async () => {
    const request = ++latestRequest;
    const state = await read();
    if (state.accent && request > latestApplied) {
      applyAccent(state.accent);
      latestApplied = request;
    }
    return state;
  };
}
