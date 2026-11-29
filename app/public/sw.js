// Housewright's service worker: web push reminders only (Phase 11,
// D-215). It caches nothing and never reads the household's data: it
// shows what the push carries, which is either a task title the person
// chose to share or nothing at all ("contentless": the push has no
// payload, and the notification only says something is due).
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('push', (event) => {
  let title = 'Housewright';
  let body = 'You have something due.';
  if (event.data) {
    try {
      const d = event.data.json();
      if (d && typeof d.title === 'string' && d.title) body = `Due now: ${d.title}`;
    } catch {
      /* not ours: show the plain sentence */
    }
  }
  event.waitUntil(
    self.registration.showNotification(title, {
      body,
      tag: 'housewright-due',
      icon: 'favicon.svg',
      data: { url: self.registration.scope },
    }),
  );
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const url = (event.notification.data && event.notification.data.url) || self.registration.scope;
  event.waitUntil(
    self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((list) => {
      for (const c of list) {
        if ('focus' in c) return c.focus();
      }
      return self.clients.openWindow(url);
    }),
  );
});
