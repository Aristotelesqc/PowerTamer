// Pure geometry and report core for the UI layout harness (#205).
//
// Works only on serializable data: rectangles in CSS pixels, container padding and
// scroll metrics, and environment metadata. It must not import or reference
// PowerTamer code, Playwright, Svelte, Tauri, Vite or the DOM.
//
// The whole module lives inside one factory so that compose.mjs can inline it into
// a Playwright CLI run-code file, which has no import, require or process. Keep
// every helper inside the factory; core.test.mjs checks that it runs isolated.

export function createGeometryCore() {
  const SCHEMA = 'ui-geometry-report/1';
  const DEFAULT_TOLERANCE_PX = 0.5;
  const STRUCTURAL_SHIFT_PX = 1;
  const UNAVAILABLE = 'unavailable';
  const RECT_PROPERTIES = ['x', 'y', 'width', 'height'];
  const EDGES = ['top', 'right', 'bottom', 'left'];
  const AXES = ['inline', 'block'];

  function round(value) {
    return Math.round(value * 1000) / 1000;
  }

  function finite(value, name) {
    if (typeof value !== 'number' || !Number.isFinite(value)) {
      throw new TypeError(`${name} must be a finite number, received ${JSON.stringify(value)}`);
    }
    return value;
  }

  function rect(value, name = 'rect') {
    if (!value || typeof value !== 'object') throw new TypeError(`${name} must be an object`);
    const result = {};
    for (const property of RECT_PROPERTIES) result[property] = finite(value[property], `${name}.${property}`);
    if (result.width < 0 || result.height < 0) throw new TypeError(`${name} has a negative size`);
    return result;
  }

  function edges(value) {
    const { x, y, width, height } = rect(value);
    return { left: x, top: y, right: x + width, bottom: y + height };
  }

  function diffRects(before, after) {
    const a = rect(before, 'before');
    const b = rect(after, 'after');
    const delta = {
      x: b.x - a.x,
      y: b.y - a.y,
      width: b.width - a.width,
      height: b.height - a.height,
      right: b.x + b.width - (a.x + a.width),
      bottom: b.y + b.height - (a.y + a.height),
    };
    for (const key of Object.keys(delta)) delta[key] = round(delta[key]);
    delta.displacement = round(Math.hypot(delta.x, delta.y));
    return delta;
  }

  function insets(container, subject) {
    const outer = edges(container);
    const inner = edges(subject);
    return {
      top: round(inner.top - outer.top),
      right: round(outer.right - inner.right),
      bottom: round(outer.bottom - inner.bottom),
      left: round(inner.left - outer.left),
    };
  }

  function tolerance(spec) {
    if (spec.tolerance === undefined) return DEFAULT_TOLERANCE_PX;
    const value = finite(spec.tolerance, `${spec.id}.tolerance`);
    if (value < 0) throw new TypeError(`${spec.id}.tolerance must not be negative`);
    return value;
  }

  function exceptionsOf(spec, allowed) {
    const map = new Map();
    for (const exception of spec.exceptions ?? []) {
      if (!allowed.includes(exception?.property)) {
        throw new TypeError(`${spec.id}: exception property must be one of ${allowed.join(', ')}`);
      }
      if (typeof exception.reason !== 'string' || !exception.reason.trim()) {
        throw new TypeError(`${spec.id}: exception for ${exception.property} must state a reason`);
      }
      map.set(exception.property, exception.reason.trim());
    }
    return map;
  }

  function subjectIn(snapshot, name) {
    return snapshot?.subjects?.[name] ?? null;
  }

  function unavailable(state, subject, field, reason) {
    return { state, subject, property: field, status: UNAVAILABLE, reason };
  }

  function missing(snapshot, name, field, label) {
    const measurement = subjectIn(snapshot, name);
    if (!measurement) {
      const reason = snapshot?.unavailable?.[name] ?? 'no measurement';
      return unavailable(snapshot?.state ?? UNAVAILABLE, name, label, reason);
    }
    if (field && measurement[field] == null) {
      return unavailable(snapshot.state, name, label, `${field} not measured`);
    }
    return null;
  }

  function compare(observation, limit, exceptions) {
    const magnitude = Math.abs(observation.delta);
    const exceeded = magnitude > limit;
    const result = { ...observation, tolerance: limit, structural: magnitude >= STRUCTURAL_SHIFT_PX };
    if (exceeded && exceptions.has(observation.property)) {
      return { ...result, status: 'excepted', exception: exceptions.get(observation.property) };
    }
    return { ...result, status: exceeded ? 'fail' : 'pass' };
  }

  // Each state is compared with the first (baseline) state.
  function stableBounds(spec, snapshots) {
    const properties = spec.properties ?? RECT_PROPERTIES;
    for (const property of properties) {
      if (!RECT_PROPERTIES.includes(property)) throw new TypeError(`${spec.id}: unknown property ${property}`);
    }
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, properties);
    const [baseline, ...rest] = snapshots;
    const observations = [];
    const gap = missing(baseline, spec.subject, 'rect', 'rect');
    if (gap) return { limit, observations: [gap] };
    const before = rect(baseline.subjects[spec.subject].rect, `${baseline.state}.${spec.subject}.rect`);
    for (const snapshot of rest) {
      const absent = missing(snapshot, spec.subject, 'rect', 'rect');
      if (absent) {
        observations.push(absent);
        continue;
      }
      const after = rect(snapshot.subjects[spec.subject].rect, `${snapshot.state}.${spec.subject}.rect`);
      const delta = diffRects(before, after);
      for (const property of properties) {
        observations.push(compare({
          state: snapshot.state,
          baselineState: baseline.state,
          subject: spec.subject,
          property,
          expected: round(before[property]),
          observed: round(after[property]),
          delta: delta[property],
          unit: 'px',
          bounds: { before, after },
          displacement: delta.displacement,
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  // The subject's distance to each container edge stays constant across states.
  function stableInset(spec, snapshots) {
    const sides = spec.edges ?? EDGES;
    for (const side of sides) {
      if (!EDGES.includes(side)) throw new TypeError(`${spec.id}: unknown edge ${side}`);
    }
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, sides);
    const read = (snapshot) => missing(snapshot, spec.container, 'rect', 'rect')
      ?? missing(snapshot, spec.subject, 'rect', 'rect')
      ?? {
        insets: insets(snapshot.subjects[spec.container].rect, snapshot.subjects[spec.subject].rect),
        container: rect(snapshot.subjects[spec.container].rect),
        subject: rect(snapshot.subjects[spec.subject].rect),
      };
    const [baseline, ...rest] = snapshots;
    const first = read(baseline);
    if (first.status === UNAVAILABLE) return { limit, observations: [first] };
    const observations = [];
    for (const snapshot of rest) {
      const current = read(snapshot);
      if (current.status === UNAVAILABLE) {
        observations.push(current);
        continue;
      }
      for (const side of sides) {
        observations.push(compare({
          state: snapshot.state,
          baselineState: baseline.state,
          subject: spec.subject,
          container: spec.container,
          property: side,
          expected: first.insets[side],
          observed: current.insets[side],
          delta: round(current.insets[side] - first.insets[side]),
          unit: 'px',
          bounds: { before: first.subject, after: current.subject },
          containerBounds: { before: first.container, after: current.container },
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  // Scrollable overflow beyond the client box, checked in every state.
  function noOverflow(spec, snapshots) {
    const axes = spec.axis === undefined || spec.axis === 'both' ? AXES : [spec.axis];
    for (const axis of axes) {
      if (!AXES.includes(axis)) throw new TypeError(`${spec.id}: axis must be inline, block or both`);
    }
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, axes);
    const observations = [];
    for (const snapshot of snapshots) {
      const absent = missing(snapshot, spec.subject, 'scroll', 'scroll');
      if (absent) {
        observations.push(absent);
        continue;
      }
      const scroll = snapshot.subjects[spec.subject].scroll;
      for (const axis of axes) {
        const [content, client] = axis === 'inline'
          ? [finite(scroll.scrollWidth, 'scrollWidth'), finite(scroll.clientWidth, 'clientWidth')]
          : [finite(scroll.scrollHeight, 'scrollHeight'), finite(scroll.clientHeight, 'clientHeight')];
        observations.push(compare({
          state: snapshot.state,
          subject: spec.subject,
          property: axis,
          expected: 0,
          observed: round(content - client),
          delta: round(Math.max(0, content - client)),
          unit: 'px',
          scroll: { ...scroll },
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  // The subject stays inside the container's box in every state.
  function contained(spec, snapshots) {
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, EDGES);
    const observations = [];
    for (const snapshot of snapshots) {
      const absent = missing(snapshot, spec.container, 'rect', 'rect') ?? missing(snapshot, spec.subject, 'rect', 'rect');
      if (absent) {
        observations.push(absent);
        continue;
      }
      const container = rect(snapshot.subjects[spec.container].rect);
      const subject = rect(snapshot.subjects[spec.subject].rect);
      const inset = insets(container, subject);
      for (const side of EDGES) {
        observations.push(compare({
          state: snapshot.state,
          subject: spec.subject,
          container: spec.container,
          property: side,
          expected: '>= 0',
          observed: inset[side],
          delta: round(Math.min(0, inset[side])),
          unit: 'px',
          bounds: { subject, container },
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  const KINDS = {
    'stable-bounds': stableBounds,
    'stable-inset': stableInset,
    'no-overflow': noOverflow,
    contained,
  };

  function statusOf(observations) {
    if (observations.some(({ status }) => status === 'fail')) return 'fail';
    if (observations.some(({ status }) => status === UNAVAILABLE)) return UNAVAILABLE;
    return 'pass';
  }

  function evaluate(spec, snapshots) {
    if (!spec || typeof spec.id !== 'string' || !spec.id) throw new TypeError('invariant needs an id');
    const check = KINDS[spec.kind];
    if (!check) throw new TypeError(`${spec.id}: unknown invariant kind ${JSON.stringify(spec.kind)}`);
    if (!Array.isArray(snapshots) || snapshots.length === 0) throw new TypeError(`${spec.id}: no snapshots`);
    if (spec.kind === 'stable-bounds' || spec.kind === 'stable-inset') {
      if (snapshots.length < 2) throw new TypeError(`${spec.id}: ${spec.kind} needs at least two states`);
    }
    const { limit, observations } = check(spec, snapshots);
    return {
      invariant: spec.id,
      kind: spec.kind,
      subject: spec.subject,
      ...(spec.container ? { container: spec.container } : {}),
      status: statusOf(observations),
      tolerance: limit,
      exceptions: (spec.exceptions ?? []).map(({ property, reason }) => ({ property, reason })),
      observations,
    };
  }

  const ENVIRONMENT_FIELDS = [
    'viewport', 'devicePixelRatio', 'textScale', 'theme', 'locale', 'runtime', 'revision', 'userAgent',
  ];

  function environment(values = {}) {
    const result = {};
    for (const field of ENVIRONMENT_FIELDS) {
      const value = values[field];
      result[field] = value === undefined || value === null || value === '' ? UNAVAILABLE : value;
    }
    return result;
  }

  function signed(value) {
    return `${value > 0 ? '+' : ''}${value}`;
  }

  function line(report, result) {
    const env = report.environment;
    const viewport = env.viewport === UNAVAILABLE ? UNAVAILABLE : `${env.viewport.width}x${env.viewport.height}`;
    const context = `tolerance ${result.tolerance} px, dpr ${env.devicePixelRatio}, text ${env.textScale}, `
      + `${viewport}, ${env.locale}, ${env.theme}, ${env.runtime}`;
    const prefix = `${result.status.toUpperCase()} ${report.scenario} ${result.invariant}`;
    const worst = result.observations.find(({ status }) => status === 'fail')
      ?? result.observations.find(({ status }) => status === UNAVAILABLE);
    if (!worst) return `${prefix} (${context})`;
    if (worst.status === UNAVAILABLE) {
      return `${prefix}: ${worst.subject} ${worst.property} unavailable in "${worst.state}": ${worst.reason} (${context})`;
    }
    const where = worst.baselineState ? `from "${worst.baselineState}" to "${worst.state}"` : `in "${worst.state}"`;
    return `${prefix}: ${worst.subject}.${worst.property} expected ${worst.expected}, observed ${worst.observed} `
      + `(${signed(worst.delta)} px) ${where} (${context})`;
  }

  function buildReport({ scenario, component, states, snapshots, invariants, environment: env, command, notes }) {
    if (typeof scenario !== 'string' || !scenario) throw new TypeError('report needs a scenario id');
    const results = invariants.map((spec) => evaluate(spec, snapshots));
    const report = {
      schema: SCHEMA,
      scenario,
      component: component ?? UNAVAILABLE,
      status: statusOf(results),
      policy: {
        unit: 'CSS px',
        defaultTolerancePx: DEFAULT_TOLERANCE_PX,
        structuralShiftPx: STRUCTURAL_SHIFT_PX,
        settled: 'reducedMotion reduce, no running finite animation on the subject, its subtree or ancestors, then two animation frames',
      },
      environment: environment(env),
      command: command || UNAVAILABLE,
      states: states ?? snapshots.map(({ state }) => state),
      results,
      snapshots,
      ...(notes ? { notes } : {}),
    };
    report.summary = results.map((result) => line(report, result));
    return report;
  }

  return {
    SCHEMA,
    DEFAULT_TOLERANCE_PX,
    STRUCTURAL_SHIFT_PX,
    UNAVAILABLE,
    rect,
    diffRects,
    insets,
    evaluate,
    environment,
    buildReport,
    line,
  };
}
