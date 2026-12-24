// The fonts a page really draws its text with (#457): what the CSS asks for says nothing about
// a host that lacks the font. Read from the browser's own answer (`CSS.getPlatformFontsForNode`),
// through CDP, so nothing is added to the page.

// Every element that holds text itself, frames included, in document order.
export function textElements(root) {
  const found = [];
  const visit = (node, holder) => {
    if (node.nodeType === 3) {
      if (holder && node.nodeValue.trim()) found.push(holder);
      return;
    }
    if (['SCRIPT', 'STYLE', 'TITLE', 'NOSCRIPT'].includes(node.nodeName)) return;
    for (const child of node.children ?? []) visit(child, node.nodeId);
    for (const child of node.shadowRoots ?? []) visit(child, null);
    if (node.contentDocument) visit(node.contentDocument, null);
  };
  visit(root, null);
  return [...new Set(found)];
}

// Family names, the most used first; null when the browser cannot say. `limit` bounds the cost.
export async function usedFonts(page, limit = 200) {
  let session;
  try {
    session = await page.context().newCDPSession(page);
    await session.send('DOM.enable');
    await session.send('CSS.enable');
    const { root } = await session.send('DOM.getDocument', { depth: -1, pierce: true });
    const glyphs = new Map();
    for (const nodeId of textElements(root).slice(0, limit)) {
      const { fonts } = await session.send('CSS.getPlatformFontsForNode', { nodeId });
      for (const { familyName, glyphCount } of fonts) glyphs.set(familyName, (glyphs.get(familyName) ?? 0) + glyphCount);
    }
    return [...glyphs].sort((a, b) => b[1] - a[1]).map(([family]) => family);
  } catch {
    return null;
  } finally {
    await session?.detach().catch(() => {});
  }
}
