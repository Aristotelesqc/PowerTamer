// Sample arrangements for MonitorLayout in the lab and the primitive preview: boxes in percent of the
// drawing, as monitors-layout.ts computes them, for typical desktops. Labels are message keys.
export type SampleRotation = 0 | 90 | 180 | 270;

export interface SampleTile {
  id: string;
  labelKey: `preview-${string}`;
  left: number;
  top: number;
  width: number;
  height: number;
  rotation: SampleRotation;
}

export const MONITOR_ARRANGEMENTS: Readonly<Record<string, { ratio: number; tiles: readonly SampleTile[] }>> = {
  // A 27-inch 1440p beside a 24-inch 1080p, top edges aligned.
  'side-by-side': {
    ratio: 4480 / 1440,
    tiles: [
      { id: 'first', labelKey: 'preview-monitor-first', left: 0, top: 0, width: 57.14, height: 100, rotation: 0 },
      { id: 'second', labelKey: 'preview-monitor-second', left: 57.14, top: 0, width: 42.86, height: 75, rotation: 0 },
    ],
  },
  // A portrait 1080p turned clockwise to the left of a landscape 1440p.
  'portrait-left': {
    ratio: 3640 / 1920,
    tiles: [
      { id: 'second', labelKey: 'preview-monitor-second', left: 0, top: 0, width: 29.67, height: 100, rotation: 90 },
      { id: 'first', labelKey: 'preview-monitor-first', left: 29.67, top: 12.5, width: 70.33, height: 75, rotation: 0 },
    ],
  },
  // A portrait 4K, a landscape 1440p and a narrow portrait 1440p turned the other way, in pixels.
  three: {
    ratio: 6160 / 3840,
    tiles: [
      { id: 'third', labelKey: 'preview-monitor-third', left: 0, top: 0, width: 35.06, height: 100, rotation: 90 },
      { id: 'first', labelKey: 'preview-monitor-first', left: 35.06, top: 31.25, width: 41.56, height: 37.5, rotation: 0 },
      { id: 'second', labelKey: 'preview-monitor-second', left: 76.62, top: 16.67, width: 23.38, height: 66.67, rotation: 270 },
    ],
  },
};
