// The web app must not run inside another page's frame (security review
// WE-3): a hostile page could cover it or trick taps. A <meta> policy cannot
// forbid framing, so the app checks for itself (the host also sends
// `frame-ancestors 'none'`; see the hosting notes).

/** True when this page is shown inside a frame. */
export function isFramed(win: Pick<Window, 'top' | 'self'> = window): boolean {
  try {
    return win.top !== win.self;
  } catch {
    // A page we cannot even look at: treat it as framed.
    return true;
  }
}

/** Replace the page with a short note. Text only; nothing is started. */
export function showFramedNotice(root: HTMLElement, href: string = location.href): void {
  root.replaceChildren();
  const box = document.createElement('main');
  box.style.cssText = 'font-family:system-ui,sans-serif;max-width:32rem;margin:3rem auto;padding:0 1rem;line-height:1.5';
  const h = document.createElement('h1');
  h.textContent = 'Open Housewright in its own tab';
  const p = document.createElement('p');
  p.textContent = 'For your safety, Housewright does not run inside another page. Open it in its own browser tab.';
  const a = document.createElement('a');
  a.textContent = 'Open Housewright';
  a.href = href;
  a.target = '_blank';
  a.rel = 'noopener';
  box.append(h, p, a);
  root.append(box);
}
