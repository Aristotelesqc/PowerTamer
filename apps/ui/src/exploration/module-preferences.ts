import type { explorationSession } from './admission';

type Session = Pick<ReturnType<typeof explorationSession>, 'read' | 'write'>;
type Choice = 'on' | 'off';
export type ModulePreference = Choice | 'unavailable';

const changes = new EventTarget();

export function observeModulePreference(
  session: Session, id: string, fallback: Choice, receive: (preference: ModulePreference) => void,
): () => void {
  const key = 'module.' + id;
  let revision = 0;
  function refresh(): void {
    const reading = ++revision;
    void session.read(key).then((stored) => {
      if (reading !== revision) return;
      if (stored === null) receive(fallback);
      else receive(stored === 'on' || stored === 'off' ? stored : 'unavailable');
    }).catch(() => { if (reading === revision) receive('unavailable'); });
  }
  changes.addEventListener(key, refresh);
  refresh();
  return () => {
    revision += 1;
    changes.removeEventListener(key, refresh);
  };
}

export async function saveModulePreference(session: Session, id: string, enabled: boolean): Promise<void> {
  const key = 'module.' + id;
  await session.write(key, enabled ? 'on' : 'off');
  changes.dispatchEvent(new Event(key));
}
