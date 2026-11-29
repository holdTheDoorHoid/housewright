// Links that leave the app: the phone's dialer, the mail app, and official
// web pages (a recall notice, a registration page, a contractor's site).
//
// On the web these are ordinary links. Inside the Android and iOS apps the
// WebView does not open them itself, so the reminders plugin hands them to
// the phone (on Android ACTION_DIAL for a number, ACTION_SENDTO for mail,
// ACTION_VIEW for https; on iOS UIApplication.open, which asks before
// calling); it accepts only those three kinds.
import { currentBackend } from './api';

/** "tel:+12155550101" from "(215) 555-0101 ext 4"; null when there is no number. */
export function telHref(phone: string | null | undefined): string | null {
  if (!phone) return null;
  const main = phone.split(/ext|x|#/i)[0];
  const digits = main.replace(/[^\d+]/g, '').replace(/(?!^)\+/g, '');
  return digits.replace('+', '').length >= 3 ? `tel:${digits}` : null;
}

/** "mailto:ana@example.com", or null for anything that is not an address. */
export function mailHref(email: string | null | undefined): string | null {
  if (!email) return null;
  const e = email.trim();
  return /^[^\s@<>"]+@[^\s@<>"]+\.[^\s@<>"]+$/.test(e) ? `mailto:${encodeURIComponent(e).replace('%40', '@')}` : null;
}

/** Only links that opening would accept are shown as links (see `safeHref`). */
export function webHref(url: string | null | undefined): string | null {
  if (!url || !/^https?:\/\/[^\s]+$/i.test(url)) return null;
  return safeHref(url) ? url : null;
}

/**
 * Only these may leave the app: https, mail and phone links, and plain
 * http to this computer (a local test server). Anything else, `javascript:`
 * and `data:` above all, is refused (security review H1): some addresses
 * come from a server.
 */
export function safeHref(href: string): string | null {
  let u: URL;
  try {
    u = new URL(href);
  } catch {
    return null;
  }
  if (u.username || u.password) return null;
  if (u.protocol === 'https:' || u.protocol === 'mailto:' || u.protocol === 'tel:') return u.href;
  if (u.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(u.hostname)) return u.href;
  return null;
}

/** Open one of the hrefs above. */
export async function openExternal(href: string): Promise<void> {
  const safe = safeHref(href);
  if (!safe) throw new Error('That link cannot be opened.');
  if (currentBackend()?.kind === 'tauri') {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('plugin:reminders|open_link', { url: safe });
    return;
  }
  if (safe.startsWith('https:') || safe.startsWith('http:')) {
    window.open(safe, '_blank', 'noopener,noreferrer');
  } else {
    // mailto: and tel: only.
    location.href = safe;
  }
}
