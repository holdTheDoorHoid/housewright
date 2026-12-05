import type { Status } from './api';

export type Route =
  | { name: 'today' }
  | { name: 'tasks' }
  | { name: 'more' }
  | { name: 'task'; id: string; sheet?: 'reschedule' | 'details' }
  | { name: 'things' }
  | { name: 'thing'; id: string; edit?: 'edit' | 'label' | null }
  | { name: 'add' }
  | { name: 'history' }
  | { name: 'settings' }
  | { name: 'home-details' }
  | { name: 'deep'; section: string | null }
  | { name: 'import-history' }
  | { name: 'search' }
  | { name: 'sync' }
  | { name: 'extras' }
  | { name: 'home-assistant' }
  | { name: 'questions'; redo: boolean }
  | { name: 'plan' }
  | { name: 'suggested' }
  | { name: 'home' }
  | { name: 'costs' }
  | { name: 'labels' }
  | { name: 'scan' }
  | { name: 'binder' }
  | { name: 'contractors' }
  | { name: 'contractor'; id: string }
  | { name: 'warranties' }
  | { name: 'recalls' }
  | { name: 'insurance' }
  | { name: 'inventory'; add: boolean }
  | { name: 'supplies' }
  | { name: 'shopping' }
  | { name: 'plans'; floor: string | null; pin: string | null; place: string | null }
  | { name: 'portfolio' }
  | { name: 'properties' }
  | { name: 'links' }
  | { name: 'joblink'; task: string }
  | { name: 'reports' }
  | { name: 'report'; id: string }
  | { name: 'inspections' }
  | { name: 'alarm-log' }
  | { name: 'inspection'; id: string };

export function parse(hash: string): Route {
  const parts = hash.replace(/^#\/?/, '').split('/').filter(Boolean);
  switch (parts[0]) {
    case 'task':
      return parts[1]
        ? {
            name: 'task',
            id: parts[1],
            sheet: parts[2] === 'reschedule' || parts[2] === 'details' ? parts[2] : undefined,
          }
        : { name: 'today' };
    case 'things':
      return { name: 'things' };
    case 'tasks':
      return { name: 'tasks' };
    case 'more':
      return { name: 'more' };
    case 'thing':
      return parts[1]
        ? { name: 'thing', id: parts[1], edit: parts[2] === 'edit' || parts[2] === 'label' ? parts[2] : null }
        : { name: 'things' };
    case 'add':
      return { name: 'add' };
    case 'history':
      return { name: 'history' };
    case 'settings':
      return { name: 'settings' };
    case 'home-details':
      return { name: 'home-details' };
    case 'deep':
      return { name: 'deep', section: parts[1] ?? null };
    case 'import-history':
      return { name: 'import-history' };
    case 'search':
      return { name: 'search' };
    case 'sync':
      return { name: 'sync' };
    case 'extras':
      return { name: 'extras' };
    case 'home-assistant':
      return { name: 'home-assistant' };
    case 'questions':
      return { name: 'questions', redo: parts[1] === 'redo' };
    case 'plan':
      return { name: 'plan' };
    case 'suggested':
      return { name: 'suggested' };
    case 'home':
      return { name: 'home' };
    case 'costs':
      return { name: 'costs' };
    case 'labels':
      return { name: 'labels' };
    case 'scan':
      return { name: 'scan' };
    case 'binder':
      return { name: 'binder' };
    case 'contractors':
      return { name: 'contractors' };
    case 'contractor':
      return parts[1] ? { name: 'contractor', id: parts[1] } : { name: 'contractors' };
    case 'warranties':
      return { name: 'warranties' };
    case 'recalls':
      return { name: 'recalls' };
    case 'insurance':
      return { name: 'insurance' };
    case 'supplies':
      return { name: 'supplies' };
    case 'shopping':
      return { name: 'shopping' };
    case 'inventory':
      return { name: 'inventory', add: parts[1] === 'add' };
    case 'portfolio':
      return { name: 'portfolio' };
    case 'properties':
      return { name: 'properties' };
    case 'links':
      return { name: 'links' };
    case 'joblink':
      return parts[1] ? { name: 'joblink', task: parts[1] } : { name: 'links' };
    case 'reports':
      return { name: 'reports' };
    case 'report':
      return parts[1] ? { name: 'report', id: parts[1] } : { name: 'reports' };
    case 'inspections':
      return { name: 'inspections' };
    case 'alarm-log':
      return { name: 'alarm-log' };
    case 'inspection':
      return parts[1] ? { name: 'inspection', id: parts[1] } : { name: 'inspections' };
    case 'plans':
      // #/plans, #/plans/<floor>, #/plans/<floor>/pin/<pin>, #/plans/place/<thing>
      if (parts[1] === 'place') return { name: 'plans', floor: null, pin: null, place: parts[2] ?? null };
      return { name: 'plans', floor: parts[1] ?? null, pin: parts[2] === 'pin' ? (parts[3] ?? null) : null, place: null };
    default:
      return { name: 'today' };
  }
}

/** Shared app state. `tick` changes whenever data may have changed elsewhere
 * (a notification's Done button, another screen), so screens reload. */
export const app = $state<{ route: Route; tick: number; status: Status | null; toast: Toast | null }>({
  route: parse(typeof location === 'undefined' ? '' : location.hash),
  tick: 0,
  status: null,
  toast: null,
});

export interface Toast {
  text: string;
  actions?: { label: string; run: () => void }[];
}

export function go(hash: string): void {
  if (location.hash === hash) app.route = parse(hash);
  else location.hash = hash;
}

export function refresh(): void {
  app.tick++;
}

let toastTimer: ReturnType<typeof setTimeout> | null = null;
let toastAt = 0;
export function toast(t: Toast, ms = 8000): void {
  app.toast = t;
  toastAt = Date.now();
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (app.toast = null), ms);
}

/** A message belongs to the page it was shown on. One raised just before a
 * screen moves on ("Switched on 2 tasks", then Today) survives the move; one
 * the person has already seen does not follow them to an unrelated page. */
export const TOAST_FOLLOWS_MS = 1500;
export function routeChanged(now = Date.now()): void {
  if (app.toast && now - toastAt > TOAST_FOLLOWS_MS) {
    app.toast = null;
    if (toastTimer) clearTimeout(toastTimer);
  }
}

if (typeof window !== 'undefined') {
  window.addEventListener('hashchange', () => {
    app.route = parse(location.hash);
    routeChanged();
  });
}

/** Where a notice's `open` link (`item/<id>`, `contractor/<id>`) goes. */
export function noticeHash(open: string): string {
  const [kind, id] = open.split('/');
  if (kind === 'item' && id) return `#/thing/${id}`;
  if (kind === 'contractor' && id) return `#/contractor/${id}`;
  if (kind === 'recall') return '#/recalls';
  // A new problem report or job update (D-327).
  if (kind === 'report' && id) return `#/report/${id}`;
  if (kind === 'reports') return '#/reports';
  return '#/';
}
