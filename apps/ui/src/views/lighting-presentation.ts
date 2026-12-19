// Message ids of the Lighting page for the codes the core reports (ADR 0003: no raw code reaches
// the user). `page-catalogs.test.mjs` checks that each one resolves in every locale.

/** Error codes of a capture or of a load the page explains with a sentence. */
export const lightingReasons = ['not_listed', 'not_confirmed', 'unreachable', 'io_error', 'protocol_error',
  'unsupported_version', 'invalid_name', 'name_exists', 'not_console'] as const;

/** Load outcomes that have a sentence of their own under "Last request". */
export const lightingLoadStates = ['requested_unverified', 'verified', 'active_profile_differs', 'unreachable',
  'unknown_profile'] as const;

export function lightingReasonKey(code: string): string {
  return (lightingReasons as readonly string[]).includes(code) ? `lighting-reason-${code}` : 'lighting-reason-unknown';
}

/** Errors after which the load request may have reached OpenRGB (runtime.rs `may_have_sent`). */
export const lightingUncertainLoads = ['io_error', 'protocol_error'] as const;

/** Removes the bidi isolation marks Fluent puts around placeables (`useIsolating`). A profile
 * name PowerTamer asks OpenRGB to save must not carry them: OpenRGB stores the name as typed. */
export function plainText(text: string): string {
  return text.replace(/[\u2068\u2069]/g, '');
}

export function lightingLoadKey(lastLoad: string | undefined, activeKnown = true): string {
  if (lastLoad === undefined) return 'lighting-state-none';
  if ((lightingUncertainLoads as readonly string[]).includes(lastLoad)) return 'lighting-state-uncertain';
  if (lastLoad === 'active_profile_differs' && !activeKnown) return 'lighting-state-active_profile_differs-unnamed';
  return (lightingLoadStates as readonly string[]).includes(lastLoad) ? `lighting-state-${lastLoad}` : 'lighting-state-other';
}
