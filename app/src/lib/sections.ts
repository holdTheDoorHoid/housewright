// A thing's or task's section (D-371): the same sections, colours and icons
// as the printed binder (D-370). The tables mirror the binder's Rust code,
// crates/binder/src/text.rs `category()` (the names) and typeset.rs
// `look()` (colour and icon of "things:<category>"); sections.test.ts reads
// both files and fails if the two ever differ, like the command list test.

/** A template category, as stored on a thing ("plumbing"). */
export type Category =
  | 'safety'
  | 'heating_cooling'
  | 'plumbing'
  | 'appliances'
  | 'electrical'
  | 'exterior'
  | 'structure'
  | 'yard'
  | 'general';

/** The binder's colour names (typeset.rs `hw-pal`). */
export type BinderColour = 'plum' | 'blue' | 'heat' | 'amber' | 'green' | 'slate' | 'primary';

/** text.rs `category()`: the short (footer) name and the section title. */
export const CATEGORY_NAMES: Record<Category, [string, string]> = {
  safety: ['Safety', 'Safety'],
  heating_cooling: ['Heating', 'Heating and cooling'],
  plumbing: ['Water', 'Plumbing and water'],
  appliances: ['Appliances', 'Appliances'],
  electrical: ['Electrical', 'Electrical and power'],
  exterior: ['Outside', 'Outside the house'],
  structure: ['Structure', 'Roof, attic and structure'],
  yard: ['Yard', 'Yard, garden and pool'],
  general: ['Other', 'Other things'],
};

/** typeset.rs `look("things:<category>")`: colour and icon. */
export const CATEGORY_LOOK: Record<Category, [BinderColour, string]> = {
  safety: ['plum', 'shield'],
  plumbing: ['blue', 'droplet'],
  heating_cooling: ['heat', 'flame'],
  electrical: ['amber', 'zap'],
  appliances: ['primary', 'washing-machine'],
  structure: ['slate', 'hammer'],
  exterior: ['green', 'tree-deciduous'],
  yard: ['green', 'leaf'],
  general: ['primary', 'wrench'],
};

/** text.rs `CATEGORY_ORDER`: safety first. */
export const CATEGORY_ORDER: Category[] = [
  'safety',
  'plumbing',
  'heating_cooling',
  'electrical',
  'appliances',
  'structure',
  'exterior',
  'yard',
  'general',
];

/** The app's colour token family (app.css `.sec-*`) for a binder colour. */
const TOKENS: Record<BinderColour, string> = {
  plum: 'safety',
  blue: 'water',
  heat: 'heating',
  amber: 'electrical',
  green: 'outside',
  primary: 'teal',
  slate: 'slate',
};

export interface Section {
  /** The category it came from ("general" for none or an unknown one). */
  key: Category;
  /** The short name shown above a card's title ("Water"). */
  name: string;
  /** The longer heading ("Plumbing and water"). */
  title: string;
  /** The binder icon's name. */
  icon: string;
  /** The CSS class that colours its chip and label ("sec-water"). */
  cls: string;
}

function isCategory(c: string | null | undefined): c is Category {
  return !!c && Object.hasOwn(CATEGORY_NAMES, c);
}

/** The section for a category, like the binder: unknown or none is "Other". */
export function sectionOf(category: string | null | undefined): Section {
  const key: Category = isCategory(category) ? category : 'general';
  const [name, title] = CATEGORY_NAMES[key];
  const [colour, icon] = CATEGORY_LOOK[key];
  // "Other" is the binder's teal; on screen it is the quieter slate, so a
  // card with no section never looks like it belongs to one.
  const cls = key === 'general' ? 'sec-slate' : `sec-${TOKENS[colour]}`;
  return { key, name, title, icon, cls };
}

/** Records (facts, plans, history, documents): the binder's slate. */
export const RECORDS: Section = {
  key: 'general',
  name: 'Records',
  title: 'Records',
  icon: 'file-text',
  cls: 'sec-slate',
};
