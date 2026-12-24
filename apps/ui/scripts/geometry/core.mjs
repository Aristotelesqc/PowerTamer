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

  // Members of a multi-subject invariant: an explicit `subjects` list, or every
  // element of a measured `group` (named `group[i]`). Returns the members or an
  // unavailable observation; fewer than `min` members cannot prove anything.
  function membersOf(spec, snapshot, min = 2) {
    const state = snapshot?.state ?? UNAVAILABLE;
    const label = spec.group ?? (spec.subjects ?? []).join(',');
    let members;
    if (spec.group !== undefined) {
      const group = snapshot?.groups?.[spec.group];
      if (!group) return unavailable(state, spec.group, 'rect', snapshot?.unavailable?.[spec.group] ?? 'no measurement');
      members = group.map((measurement, index) => ({ name: `${spec.group}[${index}]`, measurement }));
    } else {
      members = [];
      for (const name of spec.subjects) {
        const absent = missing(snapshot, name, 'rect', 'rect');
        if (absent) return absent;
        members.push({ name, measurement: snapshot.subjects[name] });
      }
    }
    if (members.length < min) {
      return unavailable(state, label, 'rect', `${members.length} member(s) measured, at least ${min} needed`);
    }
    for (const member of members) {
      if (member.measurement?.rect == null) return unavailable(state, member.name, 'rect', 'rect not measured');
      member.rect = rect(member.measurement.rect, `${state}.${member.name}.rect`);
    }
    return members;
  }

  const ALIGN_EDGES = ['left', 'right', 'top', 'bottom', 'center-x', 'center-y'];

  function edgeValue(value, edge) {
    switch (edge) {
      case 'left': return value.x;
      case 'right': return value.x + value.width;
      case 'top': return value.y;
      case 'bottom': return value.y + value.height;
      case 'center-x': return value.x + value.width / 2;
      default: return value.y + value.height / 2;
    }
  }

  // A right-to-left layout is the reflection of the left-to-right one: with the same
  // text, what was at the left edge of the container is as far from its right edge.
  // Each state is compared with the first one, which has the other direction; an exception
  // names a side of that state, not of the first one. A drawing
  // of physical space does not turn: use stable-inset for it.
  function mirrored(spec, snapshots) {
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, EDGES);
    const read = (snapshot) => {
      const absent = missing(snapshot, spec.container, 'rect', 'rect');
      if (absent) return absent;
      const members = spec.subject !== undefined
        ? (missing(snapshot, spec.subject, 'rect', 'rect')
          ?? [{ name: spec.subject, rect: rect(snapshot.subjects[spec.subject].rect) }])
        : membersOf(spec, snapshot, 1);
      if (!Array.isArray(members)) return members;
      const container = rect(snapshot.subjects[spec.container].rect);
      return members.map((member) => ({ ...member, container, insets: insets(container, member.rect) }));
    };
    const [baseline, ...rest] = snapshots;
    const first = read(baseline);
    if (!Array.isArray(first)) return { limit, observations: [first] };
    const observations = [];
    for (const snapshot of rest) {
      const current = read(snapshot);
      if (!Array.isArray(current)) {
        observations.push(current);
        continue;
      }
      if (current.length !== first.length) {
        observations.push(unavailable(snapshot.state, spec.group, 'rect',
          `${current.length} member(s) measured, ${first.length} in "${baseline.state}"`));
        continue;
      }
      current.forEach((member, index) => {
        const { top, right, bottom, left } = first[index].insets;
        for (const [side, expected] of Object.entries({ top, right: left, bottom, left: right })) {
          observations.push(compare({
            state: snapshot.state,
            baselineState: baseline.state,
            subject: member.name,
            container: spec.container,
            property: side,
            expected,
            observed: member.insets[side],
            delta: round(member.insets[side] - expected),
            unit: 'px',
            bounds: { before: first[index].rect, after: member.rect },
            containerBounds: { before: first[index].container, after: member.container },
          }, limit, exceptions));
        }
      });
    }
    return { limit, observations };
  }

  // Every member shares the same edge (or centre line) as the first, in every state.
  function aligned(spec, snapshots) {
    if (!ALIGN_EDGES.includes(spec.edge)) throw new TypeError(`${spec.id}: edge must be one of ${ALIGN_EDGES.join(', ')}`);
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, [spec.edge]);
    const observations = [];
    for (const snapshot of snapshots) {
      const members = membersOf(spec, snapshot);
      if (!Array.isArray(members)) {
        observations.push(members);
        continue;
      }
      const [reference, ...rest] = members;
      const expected = round(edgeValue(reference.rect, spec.edge));
      for (const member of rest) {
        const observed = round(edgeValue(member.rect, spec.edge));
        observations.push(compare({
          state: snapshot.state,
          subject: member.name,
          reference: reference.name,
          property: spec.edge,
          expected,
          observed,
          delta: round(observed - expected),
          unit: 'px',
          bounds: { reference: reference.rect, subject: member.rect },
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  // No two members intersect, in every state. The overlap depth is the smaller of
  // the horizontal and vertical intersection extents (0 when they do not meet).
  function noOverlap(spec, snapshots) {
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, ['overlap']);
    const observations = [];
    for (const snapshot of snapshots) {
      const members = membersOf(spec, snapshot);
      if (!Array.isArray(members)) {
        observations.push(members);
        continue;
      }
      for (let i = 0; i < members.length; i += 1) {
        for (let j = i + 1; j < members.length; j += 1) {
          const a = edges(members[i].rect);
          const b = edges(members[j].rect);
          const inline = Math.min(a.right, b.right) - Math.max(a.left, b.left);
          const block = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
          const depth = round(Math.max(0, Math.min(inline, block)));
          observations.push(compare({
            state: snapshot.state,
            subject: members[i].name,
            other: members[j].name,
            property: 'overlap',
            expected: 0,
            observed: depth,
            delta: depth,
            unit: 'px',
            bounds: { subject: members[i].rect, other: members[j].rect },
          }, limit, exceptions));
        }
      }
    }
    return { limit, observations };
  }

  // The subject's distance to the chosen container edges is a multiple of `grid`
  // (DESIGN.md uses a 4 px grid), in every state. Delta is the distance to the
  // nearest grid line. Distances run from the container's padding box (inside its
  // border) by default, as spacing tokens apply there; `from: 'border'` measures
  // from the border box.
  function onGrid(spec, snapshots) {
    const from = spec.from ?? 'padding';
    if (!['padding', 'border'].includes(from)) throw new TypeError(`${spec.id}.from must be padding or border`);
    const grid = finite(spec.grid, `${spec.id}.grid`);
    if (grid <= 0) throw new TypeError(`${spec.id}.grid must be positive`);
    const sides = spec.edges ?? EDGES;
    for (const side of sides) {
      if (!EDGES.includes(side)) throw new TypeError(`${spec.id}: unknown edge ${side}`);
    }
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, sides);
    const observations = [];
    for (const snapshot of snapshots) {
      const absent = missing(snapshot, spec.container, 'rect', 'rect') ?? missing(snapshot, spec.subject, 'rect', 'rect');
      if (absent) {
        observations.push(absent);
        continue;
      }
      const outer = snapshot.subjects[spec.container];
      if (from === 'padding' && outer.border == null) {
        observations.push(unavailable(snapshot.state, spec.container, 'border', 'border not measured'));
        continue;
      }
      const inset = insets(outer.rect, snapshot.subjects[spec.subject].rect);
      if (from === 'padding') for (const side of EDGES) inset[side] = round(inset[side] - finite(outer.border[side], `${spec.container}.border.${side}`));
      for (const side of sides) {
        const nearest = Math.round(inset[side] / grid) * grid;
        observations.push(compare({
          state: snapshot.state,
          subject: spec.subject,
          container: spec.container,
          property: side,
          expected: round(nearest),
          observed: inset[side],
          delta: round(inset[side] - nearest),
          unit: 'px',
          grid,
          from,
        }, limit, exceptions));
      }
    }
    return { limit, observations };
  }

  // The subject (or every group member) is at least `width` x `height`, in every
  // state: hit targets, or a control that must not collapse.
  function minSize(spec, snapshots) {
    const minimum = {};
    for (const property of ['width', 'height']) {
      if (spec[property] !== undefined) minimum[property] = finite(spec[property], `${spec.id}.${property}`);
    }
    if (!Object.keys(minimum).length) throw new TypeError(`${spec.id}: min-size needs width, height or both`);
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, Object.keys(minimum));
    const observations = [];
    for (const snapshot of snapshots) {
      const members = spec.subject !== undefined
        ? (missing(snapshot, spec.subject, 'rect', 'rect')
          ?? [{ name: spec.subject, rect: rect(snapshot.subjects[spec.subject].rect) }])
        : membersOf(spec, snapshot, 1);
      if (!Array.isArray(members)) {
        observations.push(members);
        continue;
      }
      for (const member of members) {
        for (const [property, value] of Object.entries(minimum)) {
          const observed = round(member.rect[property]);
          observations.push(compare({
            state: snapshot.state,
            subject: member.name,
            property,
            expected: `>= ${value}`,
            observed,
            delta: round(Math.min(0, observed - value)),
            unit: 'px',
          }, limit, exceptions));
        }
      }
    }
    return { limit, observations };
  }

  // Keyboard focus follows the reading order, in every state: each stop of a Tab
  // sequence is at or below the previous one (same row: at or after it in the page's
  // `direction`, to the right by default).
  // `sequence` names a measured Tab sequence. Delta is how far the stop breaks the
  // order; rows are the same row when their vertical ranges overlap by more than
  // `rowOverlap` (half of the shorter stop by default).
  function focusOrder(spec, snapshots) {
    const limit = tolerance(spec);
    const exceptions = exceptionsOf(spec, ['block', 'inline']);
    const rowOverlap = spec.rowOverlap === undefined ? 0.5 : finite(spec.rowOverlap, `${spec.id}.rowOverlap`);
    if (rowOverlap <= 0 || rowOverlap > 1) throw new TypeError(`${spec.id}.rowOverlap must be in (0, 1]`);
    const direction = spec.direction ?? 'ltr';
    if (!['ltr', 'rtl'].includes(direction)) throw new TypeError(`${spec.id}.direction must be ltr or rtl`);
    const advance = (before, after) => (direction === 'ltr'
      ? after.x - before.x : before.x + before.width - (after.x + after.width));
    const observations = [];
    for (const snapshot of snapshots) {
      const stops = snapshot?.sequences?.[spec.sequence];
      if (!Array.isArray(stops)) {
        observations.push(unavailable(snapshot?.state ?? UNAVAILABLE, spec.sequence, 'sequence',
          snapshot?.unavailable?.[spec.sequence] ?? 'no Tab sequence measured'));
        continue;
      }
      if (stops.length < 2) {
        observations.push(unavailable(snapshot.state, spec.sequence, 'sequence', `${stops.length} focus stop(s) found, at least 2 needed`));
        continue;
      }
      for (let index = 1; index < stops.length; index += 1) {
        const before = rect(stops[index - 1].rect, `${spec.sequence}[${index - 1}].rect`);
        const after = rect(stops[index].rect, `${spec.sequence}[${index}].rect`);
        const overlap = Math.min(before.y + before.height, after.y + after.height) - Math.max(before.y, after.y);
        const sameRow = overlap > rowOverlap * Math.min(before.height, after.height);
        const [property, value] = sameRow ? ['inline', advance(before, after)] : ['block', after.y - before.y];
        observations.push(compare({
          state: snapshot.state,
          subject: stops[index].label ?? `${spec.sequence}[${index}]`,
          previous: stops[index - 1].label ?? `${spec.sequence}[${index - 1}]`,
          property,
          expected: '>= 0',
          observed: round(value),
          delta: round(Math.min(0, value)),
          unit: 'px',
          bounds: { previous: before, subject: after },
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
    mirrored,
    aligned,
    'no-overlap': noOverlap,
    'on-grid': onGrid,
    'min-size': minSize,
    'focus-order': focusOrder,
  };

  // Machine-readable catalogue of the invariant kinds: what each one checks, the
  // parameters it accepts and how many states it needs. Specs with unknown
  // parameters are rejected, so a typo cannot silently weaken a contract.
  const COMMON = ['id', 'kind', 'tolerance', 'exceptions'];
  const CATALOG = [
    {
      kind: 'stable-bounds', minStates: 2, required: ['subject'], optional: ['properties'],
      exceptionProperties: RECT_PROPERTIES,
      description: 'Subject keeps its position and size across states, relative to the first state.',
    },
    {
      kind: 'stable-inset', minStates: 2, required: ['subject', 'container'], optional: ['edges'],
      exceptionProperties: EDGES,
      description: "Subject keeps its distance to each container edge across states.",
    },
    {
      kind: 'no-overflow', minStates: 1, required: ['subject'], optional: ['axis'],
      exceptionProperties: AXES,
      description: 'Subject has no scrollable overflow beyond its client box, in every state.',
    },
    {
      kind: 'contained', minStates: 1, required: ['subject', 'container'], optional: [],
      exceptionProperties: EDGES,
      description: "Subject stays inside the container's border box, in every state.",
    },
    {
      kind: 'mirrored', minStates: 2, required: ['container'], oneOf: ['subject', 'subjects', 'group'], optional: [],
      exceptionProperties: EDGES,
      description: 'Subject or every member is the reflection, inside the container, of what it is in the first state.',
    },
    {
      kind: 'aligned', minStates: 1, required: ['edge'], oneOf: ['subjects', 'group'], optional: [],
      exceptionProperties: ALIGN_EDGES,
      description: 'Members share an edge or centre line with the first member, in every state.',
    },
    {
      kind: 'no-overlap', minStates: 1, required: [], oneOf: ['subjects', 'group'], optional: [],
      exceptionProperties: ['overlap'],
      description: 'No two members intersect, in every state.',
    },
    {
      kind: 'on-grid', minStates: 1, required: ['subject', 'container', 'grid'], optional: ['edges', 'from'],
      exceptionProperties: EDGES,
      description: "Subject insets from the container's padding box (or border box) are multiples of the grid step, in every state.",
    },
    {
      kind: 'min-size', minStates: 1, required: [], oneOf: ['subject', 'subjects', 'group'], optional: ['width', 'height'],
      exceptionProperties: ['width', 'height'],
      description: 'Subject or every member is at least the given width and/or height, in every state.',
    },
    {
      kind: 'focus-order', minStates: 1, required: ['sequence'], optional: ['rowOverlap', 'direction'],
      exceptionProperties: ['block', 'inline'],
      description: 'Each Tab stop is at or below the previous one, and after it on the same row in the given direction, in every state.',
    },
  ];

  function validate(spec) {
    const entry = CATALOG.find(({ kind }) => kind === spec.kind);
    const known = [...COMMON, ...entry.required, ...(entry.oneOf ?? []), ...entry.optional];
    for (const key of Object.keys(spec)) {
      if (!known.includes(key)) throw new TypeError(`${spec.id}: unknown parameter ${key} for ${spec.kind}`);
    }
    for (const key of entry.required) {
      if (spec[key] === undefined) throw new TypeError(`${spec.id}: ${spec.kind} needs ${key}`);
    }
    if (entry.oneOf) {
      const given = entry.oneOf.filter((key) => spec[key] !== undefined);
      if (given.length !== 1) throw new TypeError(`${spec.id}: ${spec.kind} needs exactly one of ${entry.oneOf.join(', ')}`);
      if (spec.subjects !== undefined && (!Array.isArray(spec.subjects) || !spec.subjects.length)) {
        throw new TypeError(`${spec.id}: subjects must be a non-empty array of names`);
      }
    }
    return entry;
  }

  function statusOf(observations) {
    if (observations.some(({ status }) => status === 'fail')) return 'fail';
    if (observations.some(({ status }) => status === UNAVAILABLE)) return UNAVAILABLE;
    return 'pass';
  }

  function evaluate(spec, snapshots) {
    if (!spec || typeof spec.id !== 'string' || !spec.id) throw new TypeError('invariant needs an id');
    const check = KINDS[spec.kind];
    if (!check) throw new TypeError(`${spec.id}: unknown invariant kind ${JSON.stringify(spec.kind)}`);
    const entry = validate(spec);
    if (!Array.isArray(snapshots) || snapshots.length === 0) throw new TypeError(`${spec.id}: no snapshots`);
    if (snapshots.length < entry.minStates) throw new TypeError(`${spec.id}: ${spec.kind} needs at least two states`);
    const { limit, observations } = check(spec, snapshots);
    return {
      invariant: spec.id,
      kind: spec.kind,
      subject: spec.subject ?? spec.group ?? spec.subjects ?? spec.sequence,
      ...(spec.container ? { container: spec.container } : {}),
      status: statusOf(observations),
      tolerance: limit,
      exceptions: (spec.exceptions ?? []).map(({ property, reason }) => ({ property, reason })),
      observations,
    };
  }

  const ENVIRONMENT_FIELDS = [
    'viewport', 'devicePixelRatio', 'textScale', 'theme', 'locale', 'runtime', 'platform', 'revision', 'userAgent',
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
      + `${viewport}, ${env.locale}, ${env.theme}, ${env.runtime}`
      // The operating system the browser ran on (#457), so cloud Linux evidence is never
      // read as Windows evidence. Older reports have none.
      + (env.platform && env.platform !== UNAVAILABLE ? ` on ${env.platform}` : '');
    const prefix = `${result.status.toUpperCase()} ${report.scenario} ${result.invariant}`;
    const worst = result.observations.find(({ status }) => status === 'fail')
      ?? result.observations.find(({ status }) => status === UNAVAILABLE);
    if (!worst) return `${prefix} (${context})`;
    if (worst.status === UNAVAILABLE) {
      return `${prefix}: ${worst.subject} ${worst.property} unavailable in "${worst.state}": ${worst.reason} (${context})`;
    }
    const where = worst.baselineState ? `from "${worst.baselineState}" to "${worst.state}"` : `in "${worst.state}"`;
    const subject = worst.other ? `${worst.subject} and ${worst.other}` : worst.subject;
    return `${prefix}: ${subject}.${worst.property} expected ${worst.expected}, observed ${worst.observed} `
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
    CATALOG,
    rect,
    diffRects,
    insets,
    evaluate,
    environment,
    buildReport,
    line,
  };
}
