// Message ids of the Lighting page for the codes the core reports (ADR 0003: no raw code reaches
// the user). `page-catalogs.test.mjs` checks that each one resolves in every locale.

/** Error codes of a capture or of a load the page explains with a sentence. */
export const lightingReasons = ['not_listed', 'not_confirmed', 'unreachable', 'io_error', 'protocol_error',
  'unsupported_version', 'invalid_name', 'name_exists'] as const;

/** Load outcomes that have a sentence of their own under "Last request". */
export const lightingLoadStates = ['requested_unverified', 'verified', 'active_profile_differs', 'unreachable',
  'unknown_profile'] as const;

export function lightingReasonKey(code: string): string {
  return (lightingReasons as readonly string[]).includes(code) ? `lighting-reason-${code}` : 'lighting-reason-unknown';
}

export function lightingLoadKey(lastLoad: string | undefined): string {
  if (lastLoad === undefined) return 'lighting-state-none';
  return (lightingLoadStates as readonly string[]).includes(lastLoad) ? `lighting-state-${lastLoad}` : 'lighting-state-other';
}
