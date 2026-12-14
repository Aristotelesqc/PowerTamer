import { allowedSize, catalogue, defaultWidgets, isWidgetId } from './catalogue.ts';
import type { WidgetId, WidgetSize } from './catalogue.ts';

export interface WidgetPlacement {
  id: WidgetId;
  size: WidgetSize;
}

const spans = { compact: 1, wide: 2, large: 3 };

export function defaultLayout(): WidgetPlacement[] {
  return defaultWidgets.map((id) => ({ id, size: catalogue[id].defaultSize }));
}

export function savedLayout(raw: string | null): WidgetPlacement[] {
  if (raw === null) return defaultLayout();
  try {
    const decoded: unknown = JSON.parse(raw);
    if (!Array.isArray(decoded)) return defaultLayout();
    const seen = new Set<WidgetId>();
    const valid = decoded.flatMap((entry): WidgetPlacement[] => {
      if (!entry || !isWidgetId(entry.id) || seen.has(entry.id) || !allowedSize(entry.id, entry.size)) return [];
      seen.add(entry.id);
      return [{ id: entry.id, size: entry.size }];
    });
    return decoded.length && !valid.length ? defaultLayout() : valid;
  } catch {
    return defaultLayout();
  }
}

export function moveWidget(
  entries: readonly WidgetPlacement[], id: WidgetId, targetIndex: number,
): WidgetPlacement[] {
  const from = entries.findIndex((entry) => entry.id === id);
  if (from < 0 || from === targetIndex || targetIndex < 0 || targetIndex >= entries.length) return [...entries];
  const next = [...entries];
  const [widget] = next.splice(from, 1);
  next.splice(targetIndex, 0, widget!);
  return next;
}

/** CSS grid wraps in source order. Only a narrow container can override a chosen span. */
export function packWidgets(entries: readonly WidgetPlacement[], columns: 2 | 3 | 4): number[] {
  return entries.map(({ size }) => Math.min(columns, spans[size]));
}
