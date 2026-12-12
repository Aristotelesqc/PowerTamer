import { allowedSize, catalogue, defaultWidgets, isWidgetId } from './catalogue';
import type { WidgetId, WidgetSize } from './catalogue';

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
    return decoded.flatMap((entry): WidgetPlacement[] => {
      if (!entry || !isWidgetId(entry.id) || seen.has(entry.id) || !allowedSize(entry.id, entry.size)) return [];
      seen.add(entry.id);
      return [{ id: entry.id, size: entry.size }];
    });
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

/** Pack consecutive items in reading order. Fill spare cells where a widget in
 * the current row can use them. A later row never moves ahead of an earlier one. */
export function packWidgets(entries: readonly WidgetPlacement[], columns: 2 | 3 | 4): number[] {
  const widths: number[] = [];
  let remaining = columns;
  let rowStart = 0;

  function fillRoom(end: number): void {
    for (let index = end - 1; remaining && index >= rowStart; index -= 1) {
      const room = Math.max(...catalogue[entries[index]!.id].sizes.map((size) => spans[size])) - widths[index]!;
      const stretch = Math.min(remaining, room);
      widths[index]! += stretch;
      remaining -= stretch;
    }
  }

  for (let index = 0; index < entries.length; index += 1) {
    const width = Math.min(columns, spans[entries[index]!.size]);
    if (width > remaining) {
      fillRoom(index);
      rowStart = index;
      remaining = columns;
    }
    widths.push(width);
    remaining -= width;
  }
  fillRoom(entries.length);
  return widths;
}
