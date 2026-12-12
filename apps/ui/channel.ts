// Same channel resolution as the Rust build (build_info/identity.rs and environment.rs): exploratory
// content is compiled out of `stable` (ADR 0022 §3), so the frontend bundle needs the host's channel.
// A set but empty variable counts as set, like `Option::is_some` in Rust (`stable` with a tag).
export function explorationAllowed(env: Record<string, string | undefined>): boolean {
  const channel = env.POWERTAMER_BUILD_CHANNEL ?? (env.POWERTAMER_RELEASE_TAG !== undefined ? 'stable' : 'local');
  if (!['local', 'pr', 'dev', 'stable'].includes(channel)) {
    throw new Error(`Unknown POWERTAMER_BUILD_CHANNEL: ${channel}`);
  }
  // Rust also rejects a release tag with a non-stable channel; that build fails there regardless.
  return channel !== 'stable';
}
