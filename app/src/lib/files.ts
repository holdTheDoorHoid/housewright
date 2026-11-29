// Files in and out of the core: reading a picked file, showing stored
// photos, and handing PDFs and backups to the platform (D-71, D-75).
//
// On the web a file is opened as a blob URL or downloaded. On Android and
// iOS the WebView cannot show a PDF or download a file, so the core writes
// it to the app's cache and the phone's own viewer (Quick Look on iOS) or
// share sheet opens it.

import { download, currentBackend, type DownloadCommands } from './api';

export async function readFile(f: File): Promise<Uint8Array> {
  return new Uint8Array(await f.arrayBuffer());
}

// What may ever be shown or opened (security review WE-1). Attachment types
// arrive from other devices and are not trusted: only these four are used
// exactly as given; anything else is a plain download of unknown bytes.
const IMAGE_TYPES = ['image/jpeg', 'image/png', 'image/webp'];
const OPENABLE_TYPES = [...IMAGE_TYPES, 'application/pdf'];
// Files the app itself writes for another app to take (a calendar file).
// Never the type of an attachment: the core reports only photos and PDFs.
// The phone hands one to the app that opens it; a browser saves it, and
// never shows it in a tab.
const HANDOFF_TYPES = ['text/calendar'];
const UNKNOWN_TYPE = 'application/octet-stream';

/** The type to use for a file: the given one if it is on a list, otherwise unknown bytes. */
export function safeMime(mime: string): string {
  return OPENABLE_TYPES.includes(mime) || HANDOFF_TYPES.includes(mime) ? mime : UNKNOWN_TYPE;
}

/** True when a photo of this type may be shown in the page. */
export function isShowableImage(mime: string): boolean {
  return IMAGE_TYPES.includes(mime);
}

/** A file name that cannot climb out of the downloads folder or carry markup. */
export function safeFileName(name: string): string {
  // eslint-disable-next-line no-control-regex
  const n = name.replace(/[\u0000-\u001f\u007f\\/<>:"|?*]/g, '_').replace(/^\.+/, '').trim().slice(0, 120);
  return n || 'file';
}

const urls = new Map<string, string>();

/** A blob URL for a stored attachment (cached for the page's life). */
export async function attachmentUrl(id: string, mediaType: string, thumb = false): Promise<string> {
  const key = `${id}:${thumb ? 't' : 'f'}`;
  const hit = urls.get(key);
  if (hit) return hit;
  // Never an image source from a type that is not a plain photo (an SVG can carry markup).
  if (!thumb && !isShowableImage(mediaType)) throw new Error('That file cannot be shown here.');
  const bytes = await download('attachment_file', { id, thumb });
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: thumb ? 'image/jpeg' : mediaType }));
  urls.set(key, url);
  return url;
}

function isTauri(): boolean {
  return currentBackend()?.kind === 'tauri';
}

async function native<C extends keyof DownloadCommands>(
  how: 'view_file' | 'share_file',
  cmd: C,
  args: DownloadCommands[C],
  filename: string,
  mime: string,
  title: string,
): Promise<void> {
  const { invoke } = await import('@tauri-apps/api/core');
  // Only a file NAME comes back: the phone's side looks for it in the app's
  // own shared folder and nowhere else (security review SH-2).
  const name = await invoke<string>('save_for_viewer', { cmd, args: args ?? {}, filename, mime });
  await invoke(`plugin:reminders|${how}`, { name, mime, title });
}

/** Open a file with whatever shows it best: a new tab on the web, the
 * phone's viewer on Android. */
export async function openFile<C extends keyof DownloadCommands>(
  cmd: C,
  args: DownloadCommands[C],
  filename: string,
  mime: string,
): Promise<void> {
  const type = safeMime(mime);
  const inTab = OPENABLE_TYPES.includes(type);
  if (isTauri()) {
    // Only a listed type goes to the phone's viewer; anything else to the share sheet.
    return native(type !== UNKNOWN_TYPE ? 'view_file' : 'share_file', cmd, args, safeFileName(filename), type, filename);
  }
  // Open the tab now, while the tap still counts, and cut it loose from this
  // page (no `opener`) before it goes anywhere. A blocked tab is `null`.
  // Only photos and PDFs are shown in a tab; anything else is saved.
  const w = inTab ? window.open('', '_blank') : null;
  if (w) w.opener = null;
  let bytes: Uint8Array;
  try {
    bytes = await download(cmd, args);
  } catch (e) {
    w?.close();
    throw e;
  }
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type }));
  if (w) w.location.href = url;
  else saveUrl(url, safeFileName(filename));
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

/** Save a file the person keeps (a backup, a sticker sheet): a download on
 * the web, the share sheet on Android (Drive, Files, email...). */
export async function saveFile<C extends keyof DownloadCommands>(
  cmd: C,
  args: DownloadCommands[C],
  filename: string,
  mime: string,
): Promise<void> {
  if (isTauri()) return native('share_file', cmd, args, safeFileName(filename), mime, filename);
  const bytes = await download(cmd, args);
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mime }));
  saveUrl(url, filename);
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

function saveUrl(url: string, filename: string) {
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.rel = 'noopener';
  document.body.appendChild(a);
  a.click();
  a.remove();
}

/** "1.2 MB" */
export function sizeText(n: number): string {
  if (n < 1024) return `${n} bytes`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/** Open one task in the phone's or computer's calendar app (R12, P6). */
export function addToCalendar(task: { id: string; title: string }, date?: string, time?: string): Promise<void> {
  const name = task.title.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 60) || 'task';
  return openFile('task_ics', { id: task.id, date, time }, `${name}.ics`, 'text/calendar');
}
