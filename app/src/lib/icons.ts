// The app's icons are the binder's (D-370, D-371): Lucide line icons (ISC;
// the few derived from Feather are MIT), one SVG file each in
// crates/binder/icons/, with their licence beside them. The app reads the
// same files at build time, so the screen and the printed binder can never
// drift apart. Nothing is fetched at run time.

const files = import.meta.glob('../../../crates/binder/icons/*.svg', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

/** Icon name ("droplet") to its SVG markup. */
export const ICONS: Record<string, string> = Object.fromEntries(
  Object.entries(files).map(([path, svg]) => [path.slice(path.lastIndexOf('/') + 1, -'.svg'.length), svg.trim()]),
);

export type IconName = string;

/**
 * The markup for one icon, sized by CSS, hidden from screen readers (the
 * word beside it says what it means) and drawn in the text colour.
 * Unknown names draw nothing rather than a wrong picture.
 */
export function iconMarkup(name: IconName): string {
  const svg = ICONS[name];
  if (!svg) return '';
  return svg.replace(
    '<svg ',
    '<svg aria-hidden="true" focusable="false" width="100%" height="100%" ',
  );
}
