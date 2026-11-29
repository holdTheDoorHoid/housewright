// Reminders: one interface, three implementations.
// - Android and iOS (Tauri): the `reminders` mobile plugin schedules
//   notifications with Done and Reschedule buttons, and records Done through
//   the core without opening the app (see app/src-tauri/plugins/reminders).
//   iOS holds at most 64 pending notifications, so the plugin keeps the
//   nearest ones and tops them up whenever the app runs (D-234).
// - Web: the Notifications API, only while the page is open (honest limit:
//   no background reminders on the web without a server; that is Phase 11).
// - Tests: nothing.
import { call, currentBackend, type Reminder } from './api';
import { noticeHash } from './state.svelte';

export type Permission = 'granted' | 'denied' | 'prompt' | 'unsupported';

export interface ReminderService {
  /** Plain words for Settings: what reminders can do here. */
  describe(): string;
  permission(): Promise<Permission>;
  request(): Promise<Permission>;
  /** Recompute the plan from the core and (re)schedule everything. */
  sync(): Promise<number>;
  /** A reminder for a real task in a few seconds. */
  test(inSeconds: number): Promise<Reminder>;
  /** A notification button that needs the app (Reschedule), if one was tapped. */
  takePendingAction(): Promise<{ action: string; taskId: string } | null>;
  /** What "Hide reminder details on the lock screen" does here, or null
   * where reminders never reach a lock screen (the setting is not offered). */
  lockScreenHelp(): string | null;
}

/** The help under "Hide reminder details on the lock screen", per phone. */
export const LOCK_SCREEN_HELP = {
  android:
    'Your phone still sounds or vibrates for a reminder, but shows it only after you unlock. Done and Reschedule work as before.',
  ios:
    'An iPhone app cannot hide text on the lock screen only, so reminders then say only “A reminder is due” everywhere; open Housewright to see which. Done and Reschedule work as before. To hide details on the lock screen only and keep them after unlocking, leave this off and use your iPhone’s Settings > Notifications > Housewright > Show Previews > When Unlocked.',
} as const;

class NoReminders implements ReminderService {
  describe() {
    return 'Reminders are not available here.';
  }
  async permission(): Promise<Permission> {
    return 'unsupported';
  }
  async request(): Promise<Permission> {
    return 'unsupported';
  }
  async sync() {
    return 0;
  }
  async test(): Promise<Reminder> {
    throw new Error('Reminders are not available here.');
  }
  async takePendingAction() {
    return null;
  }
  lockScreenHelp() {
    return null;
  }
}

class WebReminders implements ReminderService {
  private timers: number[] = [];
  describe() {
    return 'In a browser, reminders appear only while Housewright is open in a tab. For reminders when it is closed, use the Android app.';
  }
  async permission(): Promise<Permission> {
    if (!('Notification' in window)) return 'unsupported';
    return Notification.permission === 'default' ? 'prompt' : Notification.permission;
  }
  async request(): Promise<Permission> {
    if (!('Notification' in window)) return 'unsupported';
    const p = await Notification.requestPermission();
    return p === 'default' ? 'prompt' : p;
  }
  private show(r: Reminder) {
    if (!('Notification' in window) || Notification.permission !== 'granted') return;
    const n = new Notification(r.title, { body: r.body, tag: `task-${r.task_id}` });
    n.onclick = () => {
      window.focus();
      // A notice (warranty, licence) opens what it is about; a task opens the task.
      location.hash = r.open ? noticeHash(r.open) : `#/task/${r.task_id}`;
      n.close();
    };
  }
  private at(r: Reminder) {
    const delay = r.at_ms - Date.now();
    // Timers longer than ~24 days overflow; the plan is re-synced long before.
    if (delay < 0 || delay > 2 ** 31 - 1) return;
    this.timers.push(window.setTimeout(() => this.show(r), delay));
  }
  async sync() {
    this.timers.forEach((t) => clearTimeout(t));
    this.timers = [];
    const plan = await call('reminder_plan', {});
    plan.forEach((r) => this.at(r));
    return plan.length;
  }
  async test(inSeconds: number) {
    const r = await call('test_reminder', { in_seconds: inSeconds });
    this.at(r);
    return r;
  }
  async takePendingAction() {
    return null;
  }
  lockScreenHelp() {
    return null;
  }
}

class NativeReminders implements ReminderService {
  constructor(private platform: 'android' | 'ios') {}
  private async core() {
    return import('@tauri-apps/api/core');
  }
  lockScreenHelp() {
    return LOCK_SCREEN_HELP[this.platform];
  }
  describe() {
    return this.platform === 'ios'
      ? 'Reminders arrive as notifications with Done and Reschedule buttons, even when the app is closed. Your iPhone holds the next few weeks of reminders at a time; opening Housewright now and then tops them up.'
      : 'Reminders arrive as notifications with Done and Reschedule buttons, even when the app is closed. If you force-stop the app, Android cancels them until you open it again.';
  }
  async permission(): Promise<Permission> {
    try {
      const { checkPermissions } = await this.core();
      const p = await checkPermissions<{ notifications: string }>('reminders');
      return norm(p.notifications);
    } catch {
      return 'unsupported';
    }
  }
  async request(): Promise<Permission> {
    try {
      const { requestPermissions } = await this.core();
      const p = await requestPermissions<{ notifications: string }>('reminders');
      return norm(p.notifications);
    } catch {
      return 'unsupported';
    }
  }
  async sync() {
    try {
      const { invoke } = await this.core();
      const r = await invoke<{ scheduled: number }>('plugin:reminders|sync');
      return r.scheduled;
    } catch (e) {
      console.warn('reminder sync failed', e);
      return 0;
    }
  }
  async test(inSeconds: number) {
    const { invoke } = await this.core();
    return invoke<Reminder>('plugin:reminders|test', { inSeconds });
  }
  async takePendingAction() {
    try {
      const { invoke } = await this.core();
      const r = await invoke<{ action?: string; taskId?: string }>('plugin:reminders|pending');
      return r.action && r.taskId ? { action: r.action, taskId: r.taskId } : null;
    } catch {
      return null;
    }
  }
}

function norm(s: string | undefined): Permission {
  if (s === 'granted' || s === 'denied') return s;
  if (s === 'prompt' || s === 'prompt-with-rationale') return 'prompt';
  return 'unsupported';
}

/** Which phone the Tauri app runs on, from the WebView's user agent. An
 * iPad asks for desktop pages, so it says "Macintosh" but has touch. */
export function phonePlatform(ua: string, touchPoints: number): 'android' | 'ios' | null {
  if (/android/i.test(ua)) return 'android';
  if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && touchPoints > 1)) return 'ios';
  return null;
}

let service: ReminderService | null = null;

export function reminders(): ReminderService {
  if (service) return service;
  const b = currentBackend();
  const phone = phonePlatform(navigator.userAgent, navigator.maxTouchPoints ?? 0);
  if (b?.kind === 'wasm') service = new WebReminders();
  else if (b?.kind === 'tauri' && phone) service = new NativeReminders(phone);
  else service = new NoReminders();
  return service;
}

let timer: ReturnType<typeof setTimeout> | null = null;
/** Re-plan reminders shortly after a change (coalesces bursts of edits). */
export function resync(): void {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = null;
    reminders()
      .sync()
      .catch(() => {});
  }, 300);
}
