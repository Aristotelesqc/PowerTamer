// Tauri concatenates this with its document-start IPC setup, which ends with
// an expression. Keep the leading semicolon so both scripts run.
;(() => {
  const pendingViolations = [];
  Object.defineProperty(window, '__ptSelfCheck', { value: { pendingViolations } });
  window.addEventListener('securitypolicyviolation', (event) => {
    const data = {
      directive: event.effectiveDirective,
      blockedUri: event.blockedURI,
      sample: event.sample,
      disposition: event.disposition,
    };
    pendingViolations.push(
      window.__TAURI_INTERNALS__.invoke('record_self_check', {
        observation: { kind: 'violation', data },
      }),
    );
  });
})();
