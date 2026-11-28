/** Human-readable names for the fixed template categories. Must match
 * `CATEGORIES` in crates/core/tests/templates.rs (a vitest checks it). */
export const CATEGORY_LABELS: Record<string, string> = {
  safety: 'Safety',
  heating_cooling: 'Heating and cooling',
  plumbing: 'Plumbing and water',
  appliances: 'Appliances',
  electrical: 'Electrical and power',
  exterior: 'Outside the house',
  structure: 'Roof, attic and structure',
  yard: 'Yard, garden and pool',
};

/** The belongings categories (D-157). Must match `BELONGINGS` in
 * crates/core/src/inventory.rs (a vitest checks it). */
export const BELONGINGS: [string, string][] = [
  ['furniture', 'Furniture'],
  ['electronics', 'Electronics'],
  ['small_appliances', 'Small appliances'],
  ['jewellery', 'Jewellery and watches'],
  ['art', 'Art and decor'],
  ['tools', 'Tools and equipment'],
  ['bikes_sports', 'Bikes and sports gear'],
  ['instruments', 'Musical instruments'],
  ['collections', 'Collections'],
  ['clothing', 'Clothing (a total)'],
  ['books_media', 'Books and media'],
  ['kitchenware', 'Kitchenware'],
  ['belongings_other', 'Other belongings'],
];

export function categoryLabel(key: string | null | undefined): string {
  const b = BELONGINGS.find(([id]) => id === key);
  if (b) return b[1];
  const k = key ?? 'general';
  return CATEGORY_LABELS[k] ?? k.replaceAll('_', ' ');
}
