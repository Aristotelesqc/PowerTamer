// Minimal diagnostic overlay for the UI layout harness (#205).
//
// Injected through Playwright/CDP into a browser fixture or the isolated WebView2
// mock window only; nothing under src/ imports it, so the application bundle has
// no overlay code (geometry.test.mjs checks this). It shows container bounds, a
// spacing grid (4 px by default, DESIGN.md) and the measured size, padding and
// insets of a selected element. Hold Alt and move the pointer to select an
// element, or select one by CSS selector.
//
// The layer is passive and out of flow: a fixed, pointer-events: none host after
// <body>, with a shadow root so page CSS cannot style it. It is built with DOM and
// CSSOM APIs only (no HTML strings, no <style>), so it works under the window's
// strict CSP and Trusted Types. Like core.mjs, everything is inside one factory so
// compose.mjs can inline it into a run-code file.

export function createOverlayController() {
  const KEY = '__ptGeometryOverlay';

  // Runs in the page. Installs the overlay, or reconfigures it if present, and
  // returns its description.
  function installInPage({ key, options }) {
    if (window[key]) {
      window[key].configure(options);
      return window[key].describe();
    }
    const settings = {
      grid: 4,
      showGrid: true,
      showBounds: true,
      measure: true, // Alt-hover selection; the workbench can switch it off as its own layer
      containers: ['nav', 'main', 'section', 'article'], // generic defaults; hosts pass their own selectors
      select: null,
    };
    const colors = {
      grid: 'rgb(255 0 140 / 0.14)',
      bounds: 'rgb(0 180 255 / 0.9)',
      selected: 'rgb(255 140 0 / 0.95)',
      padding: 'rgb(120 200 80 / 0.28)',
      inset: 'rgb(255 140 0 / 0.55)',
      label: 'rgb(20 20 20 / 0.88)',
      text: 'rgb(255 255 255)',
    };
    const px = (value) => `${value}px`;
    const round = (value) => Math.round(value * 100) / 100;
    const make = (parent, style) => {
      const node = document.createElement('div');
      Object.assign(node.style, { position: 'absolute', boxSizing: 'border-box', margin: '0', padding: '0' }, style);
      parent.append(node);
      return node;
    };

    const host = document.createElement('div');
    host.setAttribute('data-pt-geometry-overlay', '');
    host.setAttribute('aria-hidden', 'true');
    Object.assign(host.style, {
      position: 'fixed', inset: '0', margin: '0', padding: '0', border: '0',
      pointerEvents: 'none', zIndex: '2147483647', contain: 'strict', overflow: 'hidden',
    });
    const root = host.attachShadow({ mode: 'open' });
    const gridLayer = make(root, { inset: '0' });
    const boundsLayer = make(root, { inset: '0' });
    const selectionLayer = make(root, { inset: '0' });
    const readout = make(root, {
      insetBlockEnd: '0.5rem', insetInlineStart: '0.5rem', maxInlineSize: 'calc(100% - 1rem)',
      padding: '0.25rem 0.5rem', borderRadius: '0.25rem', font: '12px/1.4 monospace',
      background: colors.label, color: colors.text, whiteSpace: 'pre-wrap', display: 'none',
    });
    let selected = null;
    let frame = 0;
    let boxes = [];

    function containerOf(element) {
      for (let node = element.parentElement; node; node = node.parentElement) {
        if (settings.containers.some((selector) => node.matches(selector))) return node;
      }
      return element.parentElement;
    }

    function describeElement(element) {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      const padding = ['Top', 'Right', 'Bottom', 'Left'].map((side) => round(Number.parseFloat(style[`padding${side}`]) || 0));
      const container = containerOf(element);
      const outer = container?.getBoundingClientRect();
      const insets = outer ? [box.top - outer.top, outer.right - box.right, outer.bottom - box.bottom, box.left - outer.left]
        .map(round) : null;
      const name = (node) => node ? `${node.tagName.toLowerCase()}${node.classList.length ? `.${[...node.classList].join('.')}` : ''}` : null;
      return {
        element: name(element),
        rect: { x: round(box.x), y: round(box.y), width: round(box.width), height: round(box.height) },
        padding: { top: padding[0], right: padding[1], bottom: padding[2], left: padding[3] },
        container: name(container),
        insets: insets && { top: insets[0], right: insets[1], bottom: insets[2], left: insets[3] },
      };
    }

    function drawGrid() {
      gridLayer.style.display = settings.showGrid ? 'block' : 'none';
      gridLayer.style.backgroundImage = `linear-gradient(to right, ${colors.grid} 1px, transparent 1px),`
        + ` linear-gradient(to bottom, ${colors.grid} 1px, transparent 1px)`;
      gridLayer.style.backgroundSize = `${settings.grid}px ${settings.grid}px`;
    }

    function drawBounds() {
      const elements = settings.showBounds
        ? [...new Set(settings.containers.flatMap((selector) => [...document.querySelectorAll(selector)]))]
        : [];
      while (boxes.length < elements.length) boxes.push(make(boundsLayer, { border: `1px dashed ${colors.bounds}` }));
      boxes.forEach((node, index) => {
        const element = elements[index];
        const box = element?.getBoundingClientRect();
        if (!box || (!box.width && !box.height)) {
          node.style.display = 'none';
          return;
        }
        Object.assign(node.style, {
          display: 'block', insetInlineStart: px(box.left), insetBlockStart: px(box.top),
          inlineSize: px(box.width), blockSize: px(box.height),
        });
      });
      return elements.length;
    }

    function drawSelection() {
      selectionLayer.replaceChildren();
      const info = selected?.isConnected ? describeElement(selected) : null;
      readout.style.display = info ? 'block' : 'none';
      if (!info) return null;
      const { x, y, width, height } = info.rect;
      const { top, right, bottom, left } = info.padding;
      make(selectionLayer, {
        insetInlineStart: px(x), insetBlockStart: px(y), inlineSize: px(width), blockSize: px(height),
        border: `2px solid ${colors.selected}`,
      });
      for (const [l, t, w, h] of [
        [x, y, width, top], [x, y + height - bottom, width, bottom], [x, y, left, height], [x + width - right, y, right, height],
      ]) {
        if (w > 0 && h > 0) {
          make(selectionLayer, {
            insetInlineStart: px(l), insetBlockStart: px(t), inlineSize: px(w), blockSize: px(h), background: colors.padding,
          });
        }
      }
      const container = selected.isConnected ? containerOf(selected)?.getBoundingClientRect() : null;
      if (container && info.insets) {
        const mid = { x: x + width / 2, y: y + height / 2 };
        for (const [l, t, w, h] of [
          [mid.x, container.top, 1, info.insets.top], [x + width, mid.y, info.insets.right, 1],
          [mid.x, y + height, 1, info.insets.bottom], [container.left, mid.y, info.insets.left, 1],
        ]) {
          if (w > 0 && h > 0) {
            make(selectionLayer, {
              insetInlineStart: px(l), insetBlockStart: px(t), inlineSize: px(w), blockSize: px(h), background: colors.inset,
            });
          }
        }
      }
      readout.textContent = `${info.element}  ${width} x ${height} px\n`
        + `padding ${top} ${right} ${bottom} ${left}\n`
        + (info.insets ? `inset in ${info.container}: ${info.insets.top} ${info.insets.right} ${info.insets.bottom} ${info.insets.left}` : '');
      return info;
    }

    function refresh() {
      frame = 0;
      drawGrid();
      drawBounds();
      drawSelection();
    }

    function schedule() {
      if (!frame) frame = requestAnimationFrame(refresh);
    }

    function onPointer(event) {
      if (!settings.measure || !event.altKey) return;
      const target = document.elementFromPoint(event.clientX, event.clientY);
      if (target && target !== selected) {
        selected = target;
        schedule();
      }
    }

    const resize = new ResizeObserver(schedule);
    const mutation = new MutationObserver(schedule);
    resize.observe(document.documentElement);
    mutation.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
    addEventListener('scroll', schedule, { capture: true, passive: true });
    addEventListener('resize', schedule, { passive: true });
    addEventListener('pointermove', onPointer, { capture: true, passive: true });

    const api = {
      configure(next = {}) {
        for (const field of ['grid', 'showGrid', 'showBounds', 'measure', 'containers']) {
          if (next[field] !== undefined) settings[field] = next[field];
        }
        if (!settings.measure && next.select === undefined) selected = null;
        if (next.select !== undefined) api.select(next.select);
        refresh();
        return api.describe();
      },
      select(selector) {
        selected = selector ? document.querySelector(selector) : null;
        refresh();
        return api.describe();
      },
      describe() {
        return {
          grid: settings.showGrid ? settings.grid : null,
          containers: settings.showBounds ? boxes.filter((node) => node.style.display !== 'none').length : 0,
          measure: settings.measure,
          selected: selected?.isConnected ? describeElement(selected) : null,
        };
      },
      remove() {
        cancelAnimationFrame(frame);
        resize.disconnect();
        mutation.disconnect();
        removeEventListener('scroll', schedule, { capture: true });
        removeEventListener('resize', schedule);
        removeEventListener('pointermove', onPointer, { capture: true });
        host.remove();
        delete window[key];
        return true;
      },
    };
    window[key] = api;
    document.documentElement.append(host);
    return api.configure(options ?? {});
  }

  return {
    install(page, options = {}) {
      return page.evaluate(installInPage, { key: KEY, options });
    },
    describe(page) {
      return page.evaluate((key) => window[key]?.describe() ?? null, KEY);
    },
    remove(page) {
      return page.evaluate((key) => window[key]?.remove() ?? false, KEY);
    },
  };
}
