export type WidgetSize = 'compact' | 'wide' | 'large';

interface WidgetDefinition {
  defaultSize: WidgetSize;
  sizes: readonly WidgetSize[];
  route: string;
  module?: string;
}

export const catalogue = {
  processor: { defaultSize: 'wide', sizes: ['compact', 'wide', 'large'], route: 'processor', module: 'processor' },
  graphics: { defaultSize: 'compact', sizes: ['compact', 'wide'], route: 'graphics', module: 'graphics' },
  memory: { defaultSize: 'compact', sizes: ['compact', 'wide'], route: '' },
  cooling: { defaultSize: 'wide', sizes: ['compact', 'wide', 'large'], route: 'cooling', module: 'cooling' },
  power: { defaultSize: 'compact', sizes: ['compact', 'wide'], route: 'graphics', module: 'graphics' },
  timeline: { defaultSize: 'compact', sizes: ['compact', 'wide', 'large'], route: 'activity' },
  monitors: { defaultSize: 'wide', sizes: ['compact', 'wide', 'large'], route: 'monitors', module: 'monitors' },
  profiles: { defaultSize: 'compact', sizes: ['compact', 'wide'], route: 'profiles', module: 'profiles' },
  keepAwake: { defaultSize: 'compact', sizes: ['compact', 'wide'], route: 'keepAwake' },
} as const satisfies Record<string, WidgetDefinition>;

export type WidgetId = keyof typeof catalogue;
export const widgetIds = Object.keys(catalogue) as WidgetId[];
export const widgetModules = [...new Set(widgetIds.flatMap((id) => {
  const definition: WidgetDefinition = catalogue[id];
  return definition.module ? [definition.module] : [];
}))];

export function widgetModule(id: WidgetId): string | undefined {
  const definition: WidgetDefinition = catalogue[id];
  return definition.module;
}

export const defaultWidgets: readonly WidgetId[] = ['processor', 'graphics', 'memory', 'cooling', 'power', 'timeline'];

export function isWidgetId(value: unknown): value is WidgetId {
  return typeof value === 'string' && Object.hasOwn(catalogue, value);
}

export function allowedSize(id: WidgetId, size: unknown): size is WidgetSize {
  return catalogue[id].sizes.some((candidate) => candidate === size);
}
