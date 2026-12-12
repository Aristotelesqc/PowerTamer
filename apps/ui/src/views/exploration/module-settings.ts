export const modules = ['profiles', 'processes', 'monitors', 'processor', 'graphics', 'cooling', 'lighting', 'alerts'] as const;
export type ModuleId = typeof modules[number];

export function isModule(id: string): id is ModuleId {
  return modules.some((module) => module === id);
}

export function defaultModuleState(id: ModuleId): 'on' | 'off' | 'unsupported' {
  if (id === 'lighting') return 'unsupported';
  return id === 'alerts' ? 'off' : 'on';
}
