// Checks of a page in a language nobody has translated yet (#483), for any host: text that is
// cut, crossed by another text or not translated, and a layout that does not turn from right
// to left. The host gives the page, the selector of the regions to check, the names its page
// shows as data and the regions that draw physical space.
//
// Like core.mjs, everything lives inside one factory with no imports. The functions named
// *InPage run in the browser.

export function createLanguageChecks(core) {
  function readTextInPage({ selector, separate }) {
    const VISIBLE = { visibilityProperty: true, contentVisibilityAuto: true };
    const NAMES = ['aria-label', 'aria-description', 'aria-valuetext', 'title', 'placeholder', 'alt'];
    const nameOf = (element) => {
      const slot = element.dataset?.uiSlot;
      return element.localName + (element.id ? `#${element.id}` : '') + (slot ? `[${slot}]` : [...element.classList].slice(0, 1).map((name) => `.${name}`).join(''));
    };
    return [...document.querySelectorAll(selector)].map((root) => {
      const texts = []; // the text of each box, in the order the reader sees it
      const names = [];
      const lines = [];
      const cut = new Map();
      for (const element of [root, ...root.querySelectorAll('*')]) {
        if (!element.checkVisibility(VISIBLE)) continue;
        for (const name of NAMES) {
          const value = element.getAttribute(name)?.trim();
          if (value) names.push({ in: `${nameOf(element)} ${name}`, text: value });
        }
      }
      // A sentence can hold inline elements, so a box is read whole. Another box, an image or a line
      // break inside it leaves a mark: what is on each side is not one text.
      const MARK = '\ufffc';
      const readBox = (box) => {
        const run = { in: nameOf(box), text: '' };
        texts.push(run);
        const readInline = (parent) => {
          const visible = parent.checkVisibility(VISIBLE);
          for (const node of parent.childNodes) {
            if (node.nodeType === Node.TEXT_NODE && visible) run.text += node.data;
            if (node.nodeType !== Node.ELEMENT_NODE) continue;
            const { display } = getComputedStyle(node);
            if (display === 'none') continue;
            const inline = ['inline', 'contents'].includes(display) && !(separate && node.matches(separate))
              && !node.matches('br, img, svg, input, select, textarea, video, canvas, iframe');
            if (inline) readInline(node);
            else {
              run.text += MARK;
              readBox(node);
            }
          }
        };
        readInline(box);
      };
      readBox(root);
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const element = node.parentElement;
        if (!element.checkVisibility(VISIBLE)) continue;
        if (!node.data.trim()) continue;
        const frames = [];
        let hidden = false;
        let port = null;
        for (let frame = element; frame; frame = frame === root ? null : frame.parentElement) {
          const box = frame.getBoundingClientRect();
          const style = getComputedStyle(frame);
          if (style.display === 'inline' || style.display === 'contents') continue;
          // The usual way to give a text to a screen reader only. A text squeezed on one side is cut.
          if (box.width <= 1 && box.height <= 1) hidden = true;
          // The reader sees where this box ends, even if nothing is clipped there.
          const edge = frame === root || style.backgroundColor !== 'rgba(0, 0, 0, 0)';
          const inlineEdge = edge || style.overflowX !== 'visible' || Number.parseFloat(style.borderInlineEndWidth) > 0;
          const blockEdge = edge || style.overflowY !== 'visible' || Number.parseFloat(style.borderBlockEndWidth) > 0;
          // What is further down a list or a dialog is not cut: the reader scrolls to it.
          const scrolls = frame !== root && /auto|scroll/.test(style.overflowY);
          const left = box.left + frame.clientLeft;
          const top = box.top + frame.clientTop;
          frames.push({
            name: nameOf(frame), left, right: left + frame.clientWidth, top, bottom: top + frame.clientHeight,
            inline: inlineEdge, block: blockEdge && !scrolls,
          });
          if (scrolls) {
            port = frames.at(-1);
            break;
          }
        }
        if (hidden) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        for (const line of range.getClientRects()) {
          if (line.width < 1 || line.height < 1) continue;
          // Scrolled out of view, a line crosses nothing, but its box can still cut its end.
          const away = port && (line.top >= port.bottom - 1 || line.bottom <= port.top + 1);
          if (!away) {
            lines.push({
              element, text: node.data.trim(), left: line.left, right: line.right,
              top: Math.max(line.top, port?.top ?? -Infinity), bottom: Math.min(line.bottom, port?.bottom ?? Infinity),
            });
          }
          for (const frame of frames) {
            const inline = frame.inline ? Math.max(frame.left - line.left, line.right - frame.right) : 0;
            const block = frame.block && !away ? Math.max(frame.top - line.top, line.bottom - frame.bottom) : 0;
            // A line box holds more than the ink: a quarter of it can go before a letter does.
            if (inline > 1 || block > line.height / 4) {
              cut.set(node, { text: node.data.trim(), in: frame.name, px: Math.round(Math.max(inline, block)) });
              break;
            }
          }
        }
      }
      const crossed = [];
      // Characters of an icon font stacked in one element make one icon. Two icons that cross, or an
      // icon and a text, still count.
      const symbol = ({ text }) => /^\p{Private_Use}+$/u.test(text);
      const oneIcon = (a, b) => symbol(a) && symbol(b) && a.element.parentElement === b.element.parentElement;
      lines.forEach((a, index) => {
        for (const b of lines.slice(index + 1)) {
          if (a.element === b.element || oneIcon(a, b)) continue;
          const inline = Math.min(a.right, b.right) - Math.max(a.left, b.left);
          const block = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
          if (inline > 1 && block > Math.min(a.bottom - a.top, b.bottom - b.top) / 4) crossed.push({ text: a.text, with: b.text });
        }
      });
      return {
        texts: [...texts.map(({ in: place, text }) => ({ in: place, text: text.trim() })).filter(({ text }) => text.replaceAll(MARK, '').trim()), ...names],
        cut: [...cut.values()], crossed,
      };
    });
  }

  /**
   * What is wrong with the text of each region, one line per defect. `untranslated` is the
   * function of the pseudo-language the page shows. `separate` matches the inline elements that
   * hold a message of their own beside another, as a title before its text.
   */
  async function textDefects(page, { selector, untranslated, data = [], separate }) {
    const regions = await page.evaluate(readTextInPage, { selector, separate });
    if (!regions.length) throw new Error(`no region matches ${selector}`);
    if (!regions.some(({ texts }) => texts.length)) throw new Error(`no text and no name in ${selector}`);
    return regions.flatMap(({ texts, cut, crossed }) => [
      ...texts.map(({ in: place, text }) => ({ place, text, words: untranslated(text, data) })).filter(({ words }) => words.length)
        .map(({ place, words }) => `not translated in ${place}: ${words.join(' ')}`),
      ...cut.map(({ text, in: place, px }) => `cut by ${place}, ${px} px out: ${text}`),
      ...crossed.map((pair) => `crossed: ${pair.text} / ${pair.with}`),
    ]);
  }

  async function readLayoutInPage({ selector, physical, direction }) {
    document.documentElement.dir = direction;
    const frame = () => new Promise((resolve) => { requestAnimationFrame(resolve); });
    await frame();
    await frame();
    const endless = (animation) => animation.effect?.getComputedTiming().endTime === Infinity;
    await Promise.allSettled(document.getAnimations().filter((animation) => !endless(animation)).map(({ finished }) => finished));
    const rectOf = (element) => {
      const { x, y, width, height } = element.getBoundingClientRect();
      return { x, y, width, height };
    };
    // The text that a box lays out itself: its own, and what its inline elements hold.
    const textsOf = (parent) => [...parent.childNodes].flatMap((node) => {
      if (node.nodeType === Node.TEXT_NODE) return node.data.trim() ? [node] : [];
      if (node.nodeType !== Node.ELEMENT_NODE || node.localName === 'svg') return [];
      return ['inline', 'contents'].includes(getComputedStyle(node).display) ? textsOf(node) : [];
    });
    return [...document.querySelectorAll(selector)].map((root) => {
      const members = [];
      for (const element of root.querySelectorAll('*')) {
        const { display } = getComputedStyle(element);
        const box = rectOf(element);
        const inside = physical ? element.parentElement.closest(physical) : null;
        const region = inside && root.contains(inside) ? inside : null;
        // The place of an inline element follows its sentence, and an icon is one image. A drawing
        // of physical space is compared shape by shape.
        const shape = !!element.ownerSVGElement;
        if (display === 'none' || (!(shape && region) && (shape || ['inline', 'contents'].includes(display)))
          || !box.width || !box.height || element.getAnimations().some(endless)) continue;
        const slot = element.dataset?.uiSlot;
        members.push({
          name: `${members.length} ${element.localName}${slot ? `[${slot}]` : [...element.classList].slice(0, 1).map((name) => `.${name}`).join('')}`,
          rect: box, region: region && rectOf(region),
        });
        // Where the text sits in its box: a wide paragraph can turn while its text does not.
        if (region || element.localName === 'svg') continue;
        // Line by line: a full first line would hide a short last one that stays on its side.
        const range = document.createRange();
        const rects = textsOf(element).flatMap((node) => {
          range.selectNodeContents(node);
          return [...range.getClientRects()];
        });
        const rows = [];
        for (const { left, right, top, bottom } of rects.filter(({ width, height }) => width && height).sort((a, b) => a.top - b.top)) {
          const row = rows.at(-1);
          if (row && top < (row.top + row.bottom) / 2) {
            Object.assign(row, { left: Math.min(row.left, left), right: Math.max(row.right, right), bottom: Math.max(row.bottom, bottom) });
          } else rows.push({ left, right, top, bottom });
        }
        rows.forEach(({ left, right, top, bottom }, index) => members.push({
          name: `${members.length} text of ${element.localName}, line ${index + 1}`,
          rect: { x: left, y: top, width: right - left, height: bottom - top }, region: null,
        }));
      }
      return { rect: rectOf(root), members };
    });
  }

  /**
   * What does not turn when the page goes from left to right to right to left with the same
   * text, one line per element. A region that `physical` matches turns as a whole; what it
   * holds keeps its place in it.
   */
  async function mirroringDefects(page, { selector, physical }) {
    const before = await page.evaluate(() => document.documentElement.getAttribute('dir'));
    let ltr;
    let rtl;
    try {
      ltr = await page.evaluate(readLayoutInPage, { selector, physical, direction: 'ltr' });
      rtl = await page.evaluate(readLayoutInPage, { selector, physical, direction: 'rtl' });
    } finally {
      await page.evaluate((dir) => {
        if (dir === null) document.documentElement.removeAttribute('dir');
        else document.documentElement.setAttribute('dir', dir);
      }, before);
    }
    if (!ltr.length) throw new Error(`no region matches ${selector}`);
    const snapshot = (state, container, { name, rect }) => ({ state, subjects: { container: { rect: container }, [name]: { rect } } });
    if (ltr.length !== rtl.length) return [`${ltr.length} regions from left to right, ${rtl.length} from right to left`];
    return ltr.flatMap((region, index) => {
      const turned = rtl[index];
      if (!region.members.length) return ['no element to compare'];
      const names = ({ members }) => members.map(({ name }) => name).join();
      if (names(turned) !== names(region)) return ['the two directions do not show the same elements'];
      return region.members.flatMap((member, place) => {
        const after = turned.members[place];
        const kind = member.region ? 'stable-inset' : 'mirrored';
        const { observations } = core.evaluate({ id: kind, kind, container: 'container', subject: member.name, tolerance: 1 }, [
          snapshot('ltr', member.region ?? region.rect, member), snapshot('rtl', after.region ?? turned.rect, { ...after, name: member.name }),
        ]);
        const wrong = observations.filter(({ status }) => status !== 'pass')
          .map(({ property, expected, observed }) => `${property} ${observed} instead of ${expected}`);
        return wrong.length ? [`${member.region ? 'moves' : 'does not turn'}: ${member.name} (${wrong.join(', ')})`] : [];
      });
    });
  }

  return { textDefects, mirroringDefects, readTextInPage, readLayoutInPage };
}
