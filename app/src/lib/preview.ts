// Preview builds (D-366, Owner): the first public test version, on
// Cloudflare Pages and as a sideloaded Android package. They show a small notice on
// every screen and hide every way into paid Housewright hosting (there is
// no hosted service yet); syncing with your own server stays available.
// The setting is fixed when the app is built (see preview-flag.ts).
declare const __PREVIEW__: boolean;
export const PREVIEW: boolean = typeof __PREVIEW__ === 'boolean' ? __PREVIEW__ : false;

/** Where testers report problems. */
export const REPORT_PROBLEM_URL = 'https://github.com/holdTheDoorHoid/housewright/issues';
