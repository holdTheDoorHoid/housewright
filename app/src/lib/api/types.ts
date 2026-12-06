// Mirrors crates/api/src/dto.rs. Keep the two in step: the Rust test
// `every_listed_command_is_dispatched` and the vitest `commands.test.ts`
// both check the command list.

export type TaskState =
  | 'scheduled'
  | 'due_soon'
  | 'due'
  | 'overdue'
  | 'snoozed'
  | 'paused'
  | 'not_applicable'
  | 'completed';

export type PriorityClass = 'life_safety' | 'property_loss' | 'efficiency' | 'cosmetic';
export type Role = 'owner' | 'member' | 'limited';
export type Weekday =
  | 'monday'
  | 'tuesday'
  | 'wednesday'
  | 'thursday'
  | 'friday'
  | 'saturday'
  | 'sunday';

/** Civil date, "2026-11-27". */
export type DateStr = string;
/** Clock time, "22:00" or "22:00:00". */
export type TimeStr = string;

export interface TimeRange {
  start: TimeStr;
  end: TimeStr;
}

export interface MaintenanceWindow {
  days: Weekday[];
  start: TimeStr;
  end: TimeStr;
}

export interface ReminderPrefs {
  quiet_hours?: TimeRange | null;
  maintenance_window?: MaintenanceWindow | null;
  /** The weekly digest (P5); on unless false. */
  weekly_digest?: boolean | null;
  /** Home Assistant sends this person's task reminders (D-317). */
  via_home_assistant?: boolean | null;
}

export interface ApiError {
  code: 'invalid' | 'not_found' | 'not_initialized' | 'import' | 'internal' | 'locked' | string;
  message: string;
}

export interface Member {
  id: string;
  name: string;
  role: Role;
  reminders: ReminderPrefs;
  /** A person, not the Home Assistant bridge (D-122). */
  is_person?: boolean;
  /** Family who help from afar (D-314). */
  helper?: boolean;
}

export interface PropertyInfo {
  id: string;
  name: string;
  time_zone: string;
}

export interface Status {
  initialized: boolean;
  household_name: string | null;
  me: Member | null;
  /** The property in view; null when "All properties" is chosen. */
  property: PropertyInfo | null;
  /** Every property, in the order they were added (Phase 12). */
  properties: PropertyInfo[];
  /** "All properties" is in view (two or more). */
  all_properties: boolean;
  /** ISO 4217, e.g. "USD". */
  currency: string | null;
  /** Floor plan units (D-06). */
  units: Units | null;
}

export interface Card {
  /** Which property, when the household has several. */
  property_name: string | null;
  /** Which unit (apartment), when the property has units (D-326). */
  unit_id?: string | null;
  unit_name?: string | null;
  id: string;
  title: string;
  item_id: string | null;
  item_name: string | null;
  /** Its thing's kind ("plumbing"), for the section colour and icon (D-371). */
  category?: string | null;
  room_name: string | null;
  state: TaskState;
  state_label: string;
  priority: PriorityClass;
  priority_label: string;
  due: DateStr | null;
  earliest: DateStr | null;
  overdue_after: DateStr | null;
  last_done: DateStr | null;
  /** Where this round started, for the "getting due" bar (D-351). */
  since?: DateStr | null;
  snooze_count: number;
  needs_review: boolean;
  minutes: number | null;
  owner_id: string;
  owner_name: string;
  active: boolean;
  schedule_text: string;
}

export interface Today {
  /** This week's single suggestion, if any (P3). */
  suggestion: Suggestion | null;
  /** Whether the home questions have been answered. */
  has_profile: boolean;
  tasks: Card[];
  coming_up: Card[];
  lapsed: boolean;
  welcome_back: { focus: Card[]; others_overdue: number } | null;
  active_count: number;
  suggested_count: number;
  /** Recalls that name one of your models, not yet looked at (0 when recall checks are off). */
  recall_matches: number;
  /** Things with no model recorded that share a brand and kind with a recall (quiet cards). */
  recall_quiet: number;
  /** Tasks left off because their status could not be worked out. */
  skipped_tasks: number;
}

export interface CompletionInfo {
  id: string;
  task_id: string;
  task_title: string;
  at: string;
  by_name: string;
  notes: string[];
  voided: boolean;
  attachments: AttachmentInfo[];
  costs: { kind: CostKind; minor: number; currency: string }[];
  cost_total: number | null;
  values: FieldInfo[];
  /** Who did it, when a contractor did (D-28). */
  contractor_id: string | null;
  contractor_name: string | null;
  /** "via Rivera Plumbing's link" (Phase 12). */
  via_link: string | null;
  category: CostCategory;
  /** "Was it due?" (D-340), when answered. */
  was_due: WasDue | null;
}

export type CostCategory = 'maintenance' | 'repair' | 'improvement';

export type CostKind = 'parts' | 'labour' | 'contractor' | 'other';
export type AttachmentKind = 'manual' | 'receipt' | 'warranty' | 'photo' | 'other';

export interface AttachmentInfo {
  id: string;
  name: string;
  media_type: string;
  size: number;
  kind: AttachmentKind;
  has_thumb: boolean;
  width: number | null;
  height: number | null;
  at: string | null;
  sensitive: boolean;
  /** Where a saved manual was downloaded from (D-151). */
  source: string | null;
}

/** A field value for display; sensitive values come back empty. */
export interface FieldInfo {
  key: string;
  label: string;
  value: string;
  sensitive: boolean;
}

export interface TaskDetail {
  card: Card;
  steps: string[];
  why: string | null;
  source: string | null;
  /** The page the advice comes from (manufacturer guidance, D-150). */
  source_link: string | null;
  interval: string | null;
  paused: boolean;
  not_applicable: boolean;
  completions: CompletionInfo[];
  completion_fields: FieldDef[];
  /** "What you'll need" (D-172). Never blocks Done. */
  needs: NeedLine[];
  /** Waiting for the next hardware-store trip (D-174). */
  waiting_for_store: boolean;
  /** The property's units, to put the task on one (D-326). */
  units?: { id: string; name: string }[];
  /** The unit chosen for the task itself, if any. */
  unit_set?: string | null;
  /** Whether "was it due?" is asked after Done (D-340). */
  asks_was_due: boolean;
  /** "Every 4 months instead?" when two answers in a row agree (D-340). */
  interval_suggestion: IntervalSuggestion | null;
  /** The people who take turns, in order (D-350); empty when nobody does. */
  turns: { id: string; name: string }[];
  /** Whose turn comes after the owner's. */
  next_turn: string | null;
}

// -- tools and supplies (D-166 to D-178) ---------------------------------------

export type SupplyKind = 'tool' | 'supply' | 'counted';
export type StoreType = 'hardware' | 'grocery_pharmacy' | 'appliance_parts' | 'pool_supply' | 'garden_centre';
export type SupplyStatus = 'have' | 'low' | 'out';
export type NeedStatus = 'have' | 'low' | 'buy' | 'check';

export interface SupplyTypeInfo {
  id: string;
  name: string;
  kind: SupplyKind;
  store: StoreType;
  store_label: string;
  common: boolean;
  attr_label: string | null;
  attr_key: 'size' | 'part' | null;
}

export interface SupplySuggestion {
  supply: string;
  name: string;
  attr: string | null;
}

export interface HaveRef {
  id: string;
  name: string;
  status: SupplyStatus;
  location: string | null;
  room: string | null;
  count: number | null;
  attr: string | null;
}

export interface NeedLine {
  key: string;
  supply: string;
  name: string;
  kind: SupplyKind;
  store: StoreType;
  qty: number;
  optional: boolean;
  common: boolean;
  note: string | null;
  attr: string | null;
  attr_label: string | null;
  alternates: string[];
  part_name: string | null;
  options: string[];
  status: NeedStatus;
  out: boolean;
  buy: number;
  last_one: boolean;
  check_attr: boolean;
  have: HaveRef[];
}

export interface UseOffer {
  supply_id: string;
  name: string;
  offer: 'use' | 'low';
  qty: number;
  attr: string | null;
}

/** A tool or supply the household has (D-171). */
export interface OwnedSupply {
  id: string;
  name: string;
  types: string[];
  type_names: string[];
  status: SupplyStatus;
  location: string | null;
  room_id: string | null;
  room_name: string | null;
  place: string | null;
  count: number | null;
  attr: string | null;
  attr_label: string | null;
  counted: boolean;
  kind: SupplyKind | null;
  store_label: string | null;
}

export interface SuppliesOut {
  supplies: OwnedSupply[];
  rooms: { id: string; name: string }[];
  shopping_days: number;
}

export interface ShoppingLine {
  key: string;
  supply: string;
  name: string;
  kind: SupplyKind;
  store: StoreType;
  qty: number;
  status: 'buy' | 'low';
  out: boolean;
  attr: string | null;
  part_name: string | null;
  alternates: string[];
  options: string[];
  tasks: { task_id: string; title: string; due: DateStr | null }[];
}

export interface ShoppingOut {
  /** Task id to property name, when the household has several. */
  task_property: Record<string, string>;
  days: number;
  groups: { store: StoreType; label: string; lines: ShoppingLine[] }[];
  to_buy: number;
  waiting: { task_id: string; title: string }[];
}

export interface StoredSupply {
  id: string;
  name: string;
  types: string[];
  status: SupplyStatus;
  location?: string;
  room?: string;
  count?: number;
  attr?: string;
}

export interface BoughtOut {
  supply: OwnedSupply;
  created: boolean;
  before: StoredSupply | null;
  released: string[];
}

export interface SupplyInput {
  id?: string;
  name: string;
  types: string[];
  status?: SupplyStatus;
  location?: string | null;
  room_id?: string | null;
  count?: number | null;
  attr?: string | null;
}

export interface SnoozeOption {
  key: string;
  label: string;
  date: DateStr;
}

export interface ItemRow {
  property_name: string | null;
  id: string;
  name: string;
  category: string | null;
  room_id: string | null;
  room_name: string | null;
  template: string | null;
  state: TaskState | null;
  next_due: DateStr | null;
}

export interface ItemDetail {
  row: ItemRow;
  make: string | null;
  model: string | null;
  serial: string | null;
  installed: DateStr | null;
  purchased: DateStr | null;
  fields: FieldInfo[];
  tasks: Card[];
  history: CompletionInfo[];
  /** Sticker code, "HW-7K3QM". */
  code: string;
  next: Card | null;
  attachments: AttachmentInfo[];
  edit: FieldEdit[];
  serial_sensitive: boolean;
  /** The whole thing is marked private (D-41). */
  sensitive: boolean;
  /** Where it is on a floor plan (D-25). */
  pin: { pin_id: string; floor_id: string; floor_name: string; at: Point } | null;
  price: Money | null;
  value: Money | null;
  warranty: WarrantyInfo | null;
  /** In the insurance inventory (D-157). */
  insured: boolean;
  insured_by_default: boolean;
  /** The household's choice; absent follows the default. */
  insure: 'yes' | 'no' | null;
  /** A belongings category id and its label. */
  belonging: string | null;
  belonging_label: string | null;
  /** Has a brand but no model: recalls would match it better with one (D-153). */
  wants_model: boolean;
  /** The confirmed model family's links, facts and parts (D-149). */
  maker: MakerInfo | null;
  /** Families that fit the make and model, while none is confirmed. */
  family_suggestion: LibraryMatch | null;
}

// -- the appliance library (D-147 to D-152) --------------------------------

export type MatchConfidence = 'model' | 'possible' | 'brand';

export interface FamilyHit {
  id: string;
  name: string;
  brand_name: string;
  template: { id: string; name: string } | null;
  confidence: MatchConfidence;
  reasons: string[];
  pattern: string | null;
  corrected_model: string | null;
  unverified: boolean;
}

export interface LibraryMatch {
  brands: { id: string; name: string }[];
  families: FamilyHit[];
}

export interface MakerManual {
  kind: 'manual-search' | 'product-page' | 'support-page' | 'manual-pdf' | 'parts-page' | string;
  title: string;
  url: string;
  pdf: boolean;
  unverified: boolean;
}

export interface MakerFact {
  topic: string;
  text: string;
  source: string;
  checked: DateStr | null;
  unverified: boolean;
}

/** A filter, anode or other part (for "tools and supplies"). */
export interface Consumable {
  name: string;
  part: string | null;
  alternates: string[];
  size: string | null;
  replace_every: string | null;
  for_task: string | null;
  task_title: string | null;
  source: string;
  checked: DateStr | null;
  unverified: boolean;
}

export interface FamilyInfo {
  id: string;
  name: string;
  brand_id: string;
  brand_name: string;
  category: string;
  template: { id: string; name: string } | null;
  status: string;
  years: string | null;
  description: string | null;
  model_patterns: string[];
  model_examples: string[];
  unverified: boolean;
  note: string | null;
  website: string;
  support_url: string;
  manual_search_url: string | null;
  phone: string | null;
  manuals: MakerManual[];
  facts: MakerFact[];
  consumables: Consumable[];
  warranty: { summary: string; length: string | null; source: string; checked: DateStr | null; unverified: boolean } | null;
  recalls: { title: string; date: DateStr | null; url: string }[];
  credit: string;
}

export type Follows = 'maker' | 'generic';

export interface Guidance {
  task_id: string;
  task_title: string;
  key: string;
  generic: string;
  generic_source: string;
  maker: string;
  maker_title: string | null;
  maker_steps: string[] | null;
  note: string | null;
  source: string;
  checked: DateStr | null;
  unverified: boolean;
  following: Follows | null;
}

export interface MakerInfo {
  family_id: string;
  in_library: boolean;
  family: FamilyInfo | null;
  guidance: Guidance[];
  other_kind: boolean;
}

export interface LibraryStatus {
  version: string;
  commit: string;
  published: DateStr;
  source: string;
  licence: string;
  credit: string;
  brands: number;
  families: number;
  from_update: boolean;
  shipped_version: string;
  auto: boolean;
  checked_at: string | null;
  manifest_url: string;
  problems: number;
  /** False while this version of the app trusts no library signing key
   * (TL-1): no update can be accepted, so none is looked for. */
  updates_available: boolean;
}

export interface LibraryCheck {
  newer: boolean;
  version: string;
  size: number;
  bundle_url: string | null;
  message: string;
}

export interface ManualSource {
  url: string;
  name: string;
  domains: string[];
}

export interface Supply {
  item_id: string;
  item_name: string;
  family_id: string;
  consumable: Consumable;
}

export interface Money {
  minor: number;
  currency: string;
}

export type WarrantyState = 'active' | 'ending_soon' | 'ended';

export interface WarrantyInfo {
  ends: DateStr;
  months: number | null;
  state: WarrantyState;
  days_left: number;
  provider: string | null;
  transferable: boolean;
  register_url: string | null;
  has_reference: boolean;
}

export interface WarrantyRow extends WarrantyInfo {
  item_id: string;
  name: string;
  room_name: string | null;
}

export interface Warranties {
  today: DateStr;
  ending_soon: WarrantyRow[];
  active: WarrantyRow[];
  ended: WarrantyRow[];
  without: number;
}

export interface WarrantyIn {
  remove?: boolean;
  months?: number;
  ends?: DateStr;
  provider?: string;
  register_url?: string;
  transferable?: boolean;
}

export type MatchLevel = 'model' | 'model_series' | 'brand_and_kind';

export type RecallTier = 'alert' | 'quiet';

export interface RecallMatch {
  item_id: string;
  item_name: string;
  room_name: string | null;
  level: MatchLevel;
  tier: RecallTier;
  evidence: string[];
  recall: {
    number: string;
    date: DateStr;
    title: string;
    url: string;
    hazard: string;
    remedy: string;
    products: string[];
  };
  dismissal_id: string | null;
}

export interface Recalls {
  enabled: boolean;
  synced_to: DateStr | null;
  checked_at: string | null;
  stored: number;
  /** The recall names your model (or its series): a notification, once. */
  matches: RecallMatch[];
  /** No model recorded; same brand and kind: one quiet card per thing. */
  quiet: QuietRecall[];
  dismissed: RecallMatch[];
  /** What to download from the CPSC: dates only (empty when the sync server's feed covers it). */
  next: { start: DateStr; end: DateStr; url: string }[];
  pause_ms: number;
  source: RecallSource;
}

export interface QuietRecall {
  item_id: string;
  item_name: string;
  room_name: string | null;
  make: string;
  recalls: RecallMatch[];
}

export type DirectReason = 'no_sync' | 'feed_off' | 'feed_stale';

export interface RecallSource {
  sync: boolean;
  feed_ok_at: string | null;
  server_fetched_at: string | null;
  feed_error: string | null;
  direct_reason: DirectReason | null;
  direct_due: boolean;
  feed_due: boolean;
}

// -- the master inventory (D-157) -------------------------------------------

export interface InventoryRow {
  id: string;
  name: string;
  room_id: string | null;
  room_name: string | null;
  category: string | null;
  category_label: string | null;
  belonging: boolean;
  make: string | null;
  model: string | null;
  /** Minor units in the household's currency. */
  value: number | null;
  price: number | null;
  insured: boolean;
  insured_by_default: boolean;
  chosen: boolean;
  has_photo: boolean;
  has_receipt: boolean;
  has_serial: boolean;
  private: boolean;
}

export interface Inventory {
  currency: string;
  rows: InventoryRow[];
  rooms: { id: string; name: string }[];
  categories: { id: string; label: string; belonging: boolean }[];
  total_value: number;
  total_price: number;
  insured: number;
  hidden: number;
}

export interface BelongingIn {
  name: string;
  category: string;
  room_id?: string;
  value?: string;
  price?: string;
  make?: string;
  model?: string;
  serial?: string;
  purchased?: string;
}

export interface InsuranceInfo {
  property_name: string;
  things: number;
  with_photo: number;
  with_value: number;
  with_receipt: number;
  total_value: number;
  total_price: number;
  currency: string;
  sensitive_things: number;
  sensitive_details: number;
  can_include_sensitive: boolean;
  filename: string;
}

export interface InsuranceArgs {
  include_sensitive?: boolean;
  paper?: Paper;
}

export interface FieldEdit {
  def: FieldDef;
  origin: 'template' | 'household' | 'item';
  value: string | null;
  has_value: boolean;
  sensitive: boolean;
  photo: AttachmentInfo | null;
}

export interface Room {
  id: string;
  name: string;
}

export type FieldDef = {
  key: string;
  label: string;
  sensitivity?: 'normal' | 'sensitive';
  help?: string | null;
} & (
  | { type: 'text' }
  | { type: 'number'; unit?: string | null }
  | { type: 'date' }
  | { type: 'yes_no' }
  | { type: 'choice'; options: string[] }
  | { type: 'photo' }
);

export interface TemplateSummary {
  id: string;
  name: string;
  category: string | null;
  description: string | null;
  fields: FieldDef[];
  tasks: { key: string; title: string; priority: PriorityClass; schedule_text: string }[];
}

export interface HistoryEntry {
  at: string;
  author: string;
  text: string;
}

export interface Reminder {
  /** The task, or for a notice its stable key. */
  task_id: string;
  kind: 'due' | 'follow_up' | 'rescheduled' | 'notice';
  at_ms: number;
  title: string;
  body: string;
  /** A notice opens this (`item/<id>`, `contractor/<id>`). */
  open?: string;
  /** Set when this device hides reminder details on the lock screen: the only text shown there. */
  public?: { title: string; body: string };
}

/** Answers to the home questions (core `Profile` without its id). Absent = not sure. */
export interface ProfileAnswers {
  home_type?: 'house' | 'townhouse' | 'condo' | 'apartment' | 'mobile';
  built?: 'before_1950' | '1950_1979' | '1980_1999' | '2000_2019' | '2020_on';
  /** Sent as a plain string; stored flagged (`{ value, sensitivity }`). */
  zip?: string;
  heating?: ('gas_furnace' | 'oil' | 'heat_pump' | 'electric' | 'boiler' | 'other')[];
  cooling?: ('central_ac' | 'heat_pump' | 'window_units' | 'none')[];
  water_heater?: 'tank_gas' | 'tank_electric' | 'tankless' | 'heat_pump';
  water_supply?: 'city' | 'well';
  sewer?: 'city' | 'septic';
  features?: Record<string, boolean>;
  smoke_alarms?: 'none' | 'one' | 'two_to_three' | 'four_or_more';
  smoke_power?: 'battery' | 'hardwired' | 'sealed';
  co_alarms?: 'none' | 'one' | 'two_to_three' | 'four_or_more';
  people?: { adults?: number; children?: number; older_adults?: number; pets?: boolean };
}

export interface StoredProfile extends Omit<ProfileAnswers, 'zip'> {
  id: string;
  zip?: { value: string; sensitivity: 'normal' | 'sensitive' };
}

export interface ClimateInfo {
  lookup: {
    zip: string;
    matched_zip: string;
    approximate: boolean;
    climate: { hemisphere: 'north' | 'south'; first_frost_doy?: number; last_frost_doy?: number; hard_freeze?: boolean };
  };
  first_frost: string | null;
  last_frost: string | null;
  freezes: boolean;
}

export interface PlanTask {
  card: Card;
  why: string | null;
  source: string | null;
}

export interface StartingPlan {
  switched_on: PlanTask[];
  things_recorded: number;
  new_things: number;
  suggested_count: number;
  climate: ClimateInfo | null;
}

export interface SuggestedGroup {
  item_id: string | null;
  item_name: string;
  category: string | null;
  tasks: PlanTask[];
}

export interface Suggestion {
  key: string;
  action:
    | { kind: 'add_thing'; template: string; name: string; season?: string }
    | { kind: 'switch_on'; task: string }
    | { kind: 'add_model'; item: string };
  title: string;
  body: string;
  why: string;
  source: string;
  add_label: string;
  priority: PriorityClass;
  seasonal: boolean;
}

export type SuggestionAnswer = 'added' | 'not_for_us' | 'later';

export interface Split {
  parts: number;
  labour: number;
  contractor: number;
  other: number;
  total: number;
}

export interface CostRow<K> {
  key: K;
  label: string;
  split: Split;
  jobs: number;
}

export interface CostSummary {
  currency: string;
  total: Split;
  by_year: CostRow<number>[];
  by_item: CostRow<string | null>[];
  by_property: CostRow<string>[];
  other_currency_lines: number;
}

export interface FactInfo {
  id: string;
  group: string;
  label: string;
  value: string | null;
  sensitive: boolean;
  key: string | null;
  room_id: string | null;
  room_name: string | null;
  attachments: AttachmentInfo[];
  /** The floor plan pin it is linked to. */
  pin_id: string | null;
}

export interface FactPrompt {
  key: string;
  group: string;
  label: string;
  question: string;
  hint: string;
  sensitive: boolean;
}

export interface Facts {
  property_name: string;
  groups: { key: string; label: string; sensitive_by_default: boolean; facts: FactInfo[] }[];
  prompts: FactPrompt[];
}

export interface SheetLayout {
  page_width: number;
  page_height: number;
  columns: number;
  rows: number;
  label_width: number;
  label_height: number;
  margin_left: number;
  margin_top: number;
  gap_x: number;
  gap_y: number;
  outline: boolean;
}

export interface Sticker {
  item_id: string;
  name: string;
  room_name: string | null;
  code: string;
  url: string;
  qr_svg: string;
}

export interface LabelRead {
  lines: string[];
  brand: string | null;
  model: string | null;
  serial: string | null;
  model_alternatives: string[];
  serial_alternatives: string[];
  template: { id: string; name: string } | null;
  /** Library families that fit the brand and model read (D-148). */
  family: LibraryMatch;
  /** Set when AI label reading read it (hosting): how sure it was. */
  ai_confidence?: 'high' | 'medium' | 'low';
}

type None = Record<string, never> | undefined;

/** Every command: [arguments, result]. */
export interface Commands {
  /** A one-tap move (D-323): tomorrow, saturday or skip (not for life safety). */
  quick_move: [{ id: string; how: 'tomorrow' | 'saturday' | 'skip' }, { until: DateStr; card: Card }];
  history_import_preview: [{ csv: string }, HistoryPreview];
  history_import: [{ csv: string }, { completions: number; notes: number; already: number; skipped: number }];
  search: [{ q: string }, SearchHit[]];
  set_member_helper: [{ member_id: string; helper: boolean }, Member];
  status: [None, Status];
  init: [
    { household_name?: string; property_name: string; your_name: string; time_zone: string },
    Status,
  ];
  today: [None, Today];
  mark_seen: [None, null];
  task: [{ id: string }, TaskDetail];
  complete: [
    { id: string; notes?: string; at_ms?: number },
    { completion_id: string; card: Card; supplies: UseOffer[] },
  ];
  annotate: [{ completion_id: string; text: string }, null];
  void_completion: [{ id: string }, Card];
  snooze_options: [None, SnoozeOption[]];
  snooze: [{ id: string; until: DateStr; reason?: string }, Card];
  review: [
    {
      id: string;
      action: 'change_interval' | 'reassign' | 'set_turns' | 'set_unit' | 'not_applicable' | 'pause' | 'resume';
      every?: string;
      member?: string;
      /** For set_unit: a unit id, or omitted for "from its room" (D-326). */
      unit?: string;
      /** For set_turns: who takes turns, in order; empty to stop (D-350). */
      members?: string[];
    },
    Card,
  ];
  set_active: [{ id: string; active: boolean }, Card];
  items: [None, ItemRow[]];
  item: [{ id: string }, ItemDetail];
  rooms: [None, Room[]];
  add_room: [{ name: string }, Room];
  members: [None, Member[]];
  templates: [None, TemplateSummary[]];
  add_from_template: [
    {
      template: string;
      name?: string;
      room_id?: string;
      new_room?: string;
      make?: string;
      model?: string;
      serial?: string;
      installed?: DateStr;
      values?: Record<string, string>;
      /** An appliance library family the person accepted (D-149). */
      family?: string;
    },
    { item_id: string; tasks: Card[] },
  ];
  start_small: [{ item_id?: string; n?: number }, Card[]];
  history: [None, HistoryEntry[]];
  set_reminder_prefs: [{ member_id?: string; prefs: ReminderPrefs }, Member];
  reminder_plan: [{ horizon_days?: number }, Reminder[]];
  test_reminder: [{ task_id?: string; in_seconds?: number }, Reminder];
  /** "Hide reminder details on the lock screen" (this device only; off by default). */
  lock_screen_hidden: [None, boolean];
  set_lock_screen_hidden: [{ hidden: boolean }, boolean];
  export: [None, { filename: string; json: string }];
  import: [{ json: string }, Status];
  climate_lookup: [{ zip: string }, ClimateInfo | null];
  profile: [None, { profile: StoredProfile | null; climate: ClimateInfo | null }];
  onboard: [{ profile: ProfileAnswers }, StartingPlan];
  starting_plan: [None, StartingPlan];
  all_suggested: [None, SuggestedGroup[]];
  answer_suggestion: [{ key: string; answer: SuggestionAnswer }, { switched_on: Card[] }];
  intensity: [None, IntensityOut];
  set_intensity: [{ level: Intensity }, IntensityOut];
  was_due: [{ completion_id: string; answer: WasDue }, TaskDetail];
  decide_interval: [{ task_id: string; accept: boolean }, TaskDetail];
  /** Reminders to other apps (D-341 to D-352). */
  notify_channels: [None, NotifyOverview];
  notify_save: [NotifySaveArgs, SavedChannel];
  notify_remove: [{ id: string }, null];
  notify_test: [{ id: string }, NotifyChannelOut];
  attachments: [{ about_kind: AboutKind; about_id: string }, AttachmentInfo[]];
  delete_attachment: [{ id: string }, { freed: number }];
  update_item: [
    {
      id: string;
      name?: string;
      make?: string;
      model?: string;
      serial?: string;
      installed?: string;
      purchased?: string;
      room_id?: string;
      values?: Record<string, string | null>;
      /** Amounts as typed; "" clears. */
      price?: string;
      value?: string;
      warranty?: WarrantyIn;
      /** Owner only. */
      sensitive?: boolean;
      serial_sensitive?: boolean;
      /** In the insurance inventory: yes, no, or back to the default. */
      insure?: 'yes' | 'no' | 'default';
      /** A belongings category id; "" clears it. */
      belonging?: string;
    },
    { detail: ItemDetail; offered: Card[]; no_longer_apply: Card[] },
  ];
  add_field: [
    {
      item_id: string;
      to_template?: boolean;
      label: string;
      type: FieldDef['type'];
      unit?: string;
      options?: string[];
      sensitive?: boolean;
    },
    ItemDetail,
  ];
  remove_field: [{ item_id: string; key: string }, ItemDetail];
  reveal_field: [{ item_id: string; key: string }, { value: string }];
  add_details: [
    {
      completion_id: string;
      note?: string;
      costs?: Partial<Record<CostKind, string>>;
      values?: Record<string, string>;
      /** A contractor's id, or "" for "not a contractor". */
      contractor_id?: string;
      /** Maintenance, repair or improvement (Phase 12). */
      category?: CostCategory;
    },
    TaskDetail,
  ];
  facts: [None, Facts];
  save_fact: [
    {
      id?: string;
      group: string;
      label: string;
      value?: string;
      sensitive?: boolean;
      key?: string;
      room_id?: string;
      /** Absent keeps the link; "" removes it. */
      pin_id?: string;
    },
    FactInfo,
  ];
  delete_fact: [{ id: string }, null];
  reveal_fact: [{ id: string }, { value: string }];
  costs: [None, CostSummary];
  set_currency: [{ currency: string }, Status];
  label_sheet: [{ item_ids?: string[] }, { presets: { key: string; label: string; layout: SheetLayout }[]; stickers: Sticker[] }];
  find_label: [{ text: string }, ItemRow[]];
  binder: [{ property_id?: string; include_costs?: boolean; include_notes?: boolean } | None, BinderInfo];
  set_sealed_location: [{ text: string }, BinderInfo];
  /** `years`: every 1 or 2 years (D-87); unchanged when left out. */
  set_binder_reminder: [{ on: boolean; years?: 1 | 2 }, BinderInfo];
  set_paper: [{ paper: Paper }, BinderInfo];
  /** The web's binder module records its print with this (D-80). */
  record_binder_print: [BinderReceipt, BinderInfo];
  notes: [{ about_kind: NoteAbout; about_id: string }, NoteInfo[]];
  add_note: [{ about_kind: NoteAbout; about_id: string; text: string; sensitive?: boolean }, NoteInfo[]];
  delete_note: [{ id: string }, null];
  contractors: [None, ContractorInfo[]];
  save_contractor: [ContractorIn, ContractorInfo[]];
  delete_contractor: [{ id: string }, null];
  contractor: [{ id: string }, ContractorPage];
  warranties: [None, Warranties];
  recalls: [None, Recalls];
  set_recalls: [{ on: boolean }, Recalls];
  recall_import: [{ json: string; start: DateStr; end: DateStr }, { received: number; stored: number }];
  recall_check: [{ force?: boolean } | None, Recalls];
  recalls_enabled: [None, boolean];
  dismiss_recall: [{ item_id: string; number?: string; numbers?: string[] }, Recalls];
  undismiss_recall: [{ id: string }, Recalls];
  insurance: [None, InsuranceInfo];
  inventory: [None, Inventory];
  add_belonging: [BelongingIn, { item_id: string }];
  rate_contractor: [{ id: string; rating?: number; would_hire_again?: 'yes' | 'no' | '' }, null];
  add_contractor_note: [{ id: string; text: string }, null];
  remove_contractor_note: [{ id: string }, null];
  contractor_settings: [None, ContractorSettings];
  set_contractor_settings: [{ limited_see_opinions: boolean }, ContractorSettings];
  // -- floor plans (Phase 8) --
  floors: [None, FloorInfo[]];
  save_floor: [{ id?: string; name: string; level?: number }, FloorInfo[]];
  delete_floor: [{ id: string }, FloorInfo[]];
  floor_plan: [{ floor_id: string }, PlanInfo];
  save_room_shape: [{ floor_id: string; room_id?: string; name?: string; outline?: Point[] }, PlanSaved];
  remove_room_shape: [{ id: string }, PlanInfo];
  save_walls: [{ floor_id: string; walls: { id?: string; a: Point; b: Point; thickness?: number | null }[] }, PlanSaved];
  delete_wall: [{ id: string }, PlanInfo];
  save_opening: [
    { id?: string; wall_id: string; kind: OpeningKind; offset: number; width: number; swing?: Swing | null },
    PlanSaved,
  ];
  delete_opening: [{ id: string }, PlanInfo];
  save_pin: [
    { id?: string; floor_id: string; at: Point; item_id?: string; label?: string; wall_id?: string; sensitive?: boolean },
    PlanSaved,
  ];
  delete_pin: [{ id: string }, PlanInfo];
  save_label: [{ id?: string; floor_id: string; at: Point; text: string; sensitive?: boolean }, PlanSaved];
  delete_label: [{ id: string }, PlanInfo];
  set_background: [
    { floor_id: string; attachment_id?: string | null; at?: Point; width?: number; opacity?: number },
    PlanInfo,
  ];
  set_units: [{ units: Units }, Status];
  plan_restore: [{ floor_id: string; to: PlanState; from: PlanState }, { plan: PlanInfo; renamed: Record<string, string> }];
  // -- sync (Phase 6) --
  sync_status: [None, SyncStatus];
  sync_check_server: [{ server: string }, { ok: boolean; version: string; time_ms: number; registration_open: boolean }];
  sync_setup: [{ server: string; device_name: string; registration_token?: string }, RecoveryKeyOut];
  sync_confirm_recovery: [None, SyncStatus];
  sync_now: [None, { report: SyncReport; status: SyncStatus }];
  /** One short step of a sync (review SY-1): call again until `done`. */
  sync_step: [None, { done: boolean; report: SyncReport; status: SyncStatus; new_reports?: number }];
  sync_devices: [None, SyncDevice[]];
  sync_invite: [{ who: 'device' | 'person' | 'home_assistant'; name?: string; role?: Role }, Invitation];
  sync_invite_poll: [None, PairState];
  sync_invite_confirm: [{ matches: boolean }, PairState];
  sync_invite_cancel: [None, null];
  sync_join: [{ server?: string; code: string; device_name: string }, PairState];
  sync_join_poll: [None, PairState];
  sync_join_confirm: [{ matches: boolean }, PairState];
  sync_restore: [{ server: string; recovery_key: string; device_name: string }, Status];
  sync_remove_device: [{ id: string; recovery_key?: string }, SyncDevice[]];
  sync_set_bridge: [{ id: string; bridge: boolean }, SyncDevice[]];
  sync_new_recovery_key: [{ recovery_key: string }, RecoveryKeyOut];
  sync_stop: [None, SyncStatus];
  sync_dismiss_notices: [None, SyncStatus];
  /** Same household, new server address (after moving it, D-217). */
  sync_move_server: [{ server: string }, SyncStatus];
  // -- Housewright hosting and extras (Phase 11) --
  hosting_info: [{ server: string }, { server: string; info: HostingInfo }];
  hosting_status: [None, HostingStatus];
  hosting_signin_start: [{ server: string; email: string }, { match_number: string; expires_ms: number }];
  hosting_signin_poll: [{ code?: string }, { state: 'waiting' | 'done' | 'expired' }];
  hosting_start: [{ device_name: string }, RecoveryKeyOut];
  hosting_checkout: [{ plan: 'month' | 'year' | 'texts' | 'labels' }, { url: string }];
  hosting_blocks: [{ blocks: number }, HostingStatus];
  hosting_portal: [None, { url: string }];
  hosting_cancel: [None, HostingStatus];
  hosting_resume: [None, HostingStatus];
  hosting_download: [None, { url: string }];
  hosting_delete_account: [{ email: string }, HostingStatus];
  hosting_signout: [None, HostingStatus];
  hosting_page_check: [{ server?: string }, PageCheck];
  /** Forget the newest tenant page release seen from this server, then check again (review P6). */
  hosting_page_trust_again: [{ server?: string }, PageCheck];
  /** From what this device last saw (no network): the lapse banner and the extras on. */
  hosting_banner: [None, { banner: string | null; extras: ExtraName[] }];
  extras_status: [None, ExtrasStatus];
  extras_set: [{ extra: ExtraName; on: boolean; disclosure?: number }, ExtrasStatus];
  extras_add_destination: [
    { channel: 'email' | 'sms' | 'push'; address?: string; push?: PushSubscriptionKeys; include_title: boolean },
    { id: string; needs_code: boolean },
  ];
  extras_verify: [{ id: string; code: string }, ExtrasStatus];
  extras_remove: [{ id: string }, ExtrasStatus];
  extras_upload_reminders: [None, number];
  library: [None, LibraryStatus];
  library_set_updates: [{ auto: boolean }, LibraryStatus];
  library_check: [{ manifest: string }, LibraryCheck];
  library_reset: [None, LibraryStatus];
  library_match: [{ make: string; model: string; template?: string | null }, LibraryMatch];
  library_families: [{ template?: string | null; brand?: string | null }, FamilyHit[]];
  library_family: [{ id: string }, FamilyInfo];
  /** A family id, 'none' (none of the suggestions fit), or null to clear. */
  set_family: [{ item_id: string; family: string | null }, ItemDetail];
  choose_guidance: [{ task_id: string; follow: Follows }, ItemDetail];
  manual_source: [{ item_id: string; url: string }, ManualSource];
  supplies: [None, Supply[]];
  supply_types: [None, { types: SupplyTypeInfo[]; stores: { key: StoreType; label: string }[] }];
  supply_suggest: [{ query: string }, SupplySuggestion[]];
  tools_supplies: [None, SuppliesOut];
  save_supply: [SupplyInput, OwnedSupply];
  update_supply: [{ id: string; status?: SupplyStatus; delta?: number }, OwnedSupply];
  delete_supply: [{ id: string }, null];
  shopping_list: [{ days?: number; for_bridge?: boolean }, ShoppingOut];
  shopping_bought: [{ key: string; qty?: number; location?: string; room_id?: string }, BoughtOut];
  shopping_undo: [{ supply_id: string; before: StoredSupply | null }, null];
  set_shopping_days: [{ days: number }, number];
  snooze_store_trip: [{ id: string }, Card];
  use_supplies: [{ uses?: { id: string; qty: number }[]; low?: string[] }, null];
  properties: [None, PropertyFull[]];
  add_property: [{ name: string; address?: string; time_zone?: string }, PropertyFull];
  save_property: [
    { id: string; name: string; address?: string; units?: { id?: string; name: string; room_ids: string[] }[] },
    PropertyFull,
  ];
  set_current_property: [{ id: string | null }, Status];
  portfolio: [None, Portfolio];
  cost_report: [{ year?: number; property_id?: string }, CostReport];
  share_links: [None, LinkInfo[]];
  link_options: [{ property_id?: string; unit_id?: string }, LinkOptions];
  create_report_link: [
    {
      property_id: string;
      unit_id?: string;
      label?: string;
      title?: string;
      areas: string[];
      emergency: [string, string][];
      note?: string;
      days?: number;
      /** Lasts while the tenant lives there (D-328). */
      until_move_out?: boolean;
      /** Made for "Report a problem" stickers (D-358). */
      stickers?: boolean;
    },
    LinkInfo,
  ];
  create_job_link: [
    {
      task_id: string;
      contractor_id?: string;
      include_steps?: boolean;
      include_place?: boolean;
      notes?: string;
      photo_ids?: string[];
      days?: number;
    },
    LinkInfo,
  ];
  revoke_link: [{ id: string }, LinkInfo];
  extend_link: [{ id: string; days: number }, LinkInfo];
  links_check: [None, LinksCheck];
  links_status: [None, { last_error: string | null; refused: number; page_warning?: string | null }];
  reports: [{ open_only?: boolean; link_id?: string }, ReportRow[]];
  report: [{ id: string }, ReportDetail];
  report_status: [{ id: string; status: ReportStatus; text?: string }, ReportDetail];
  report_to_task: [
    { id: string; title?: string; owner_id?: string; contractor_id?: string; room_id?: string; item_id?: string; message?: string },
    ReportDetail,
  ];
  confirm_job: [{ id: string; message?: string; again?: boolean }, ReportDetail];
  delete_report: [{ id: string }, null];
  inspections: [None, InspectionRow[]];
  new_inspection: [
    { property_id: string; unit_id?: string; kind: InspectionKind; date?: DateStr; tenant?: string; compare_to?: string },
    InspectionFull,
  ];
  inspection: [{ id: string }, InspectionFull];
  save_inspection: [
    { id: string; date?: DateStr; tenant?: string; notes?: string; rooms?: InspectionRoom[] },
    InspectionFull,
  ];
  sign_inspection: [{ id: string; name: string; role: string; date?: DateStr }, InspectionFull];
  delete_inspection: [{ id: string }, null];
  /** One contractor's open jobs, each with its own link (D-330). */
  contractor_jobs: [{ id: string }, ContractorJobs];
  /** The smoke and CO alarm log for a property or one unit (D-329). */
  alarm_log: [{ property_id?: string; unit_id?: string }, AlarmLog];
  /** "Report a problem" stickers for one report link (D-352); offline. */
  report_stickers: [{ link_id: string }, ReportStickers];
  /** Put things on a link's stickers and send its page again (D-352). */
  prepare_report_stickers: [{ link_id: string; item_ids: string[]; confirm_shared?: boolean }, ReportStickers];
  /** Take things off a link's stickers and send its page again (D-361). */
  remove_report_stickers: [{ link_id: string; item_ids: string[] }, ReportStickers];
  /** What first run and the home questions set up, and who may change it (D-368). */
  home_details: [None, HomeDetails];
  /** Change only the ZIP code; empty clears it (and the climate). Owners and members. */
  set_zip: [{ zip: string }, HomeDetails];
  /** Change this person's own name. */
  set_my_name: [{ name: string }, HomeDetails];
  /** Owners only. */
  set_household_name: [{ name: string }, HomeDetails];
  /** The home's and the household's time zone. Owners only. */
  set_time_zone: [{ time_zone: string }, HomeDetails];
  /** "Get to know your home": the deeper questions and what is recorded (D-369). */
  deep_questions: [None, DeepQuestions];
  /** Save one answer as a fact, quirk note or contractor. Owners and members. */
  deep_answer: [DeepAnswer, DeepQuestions];
}

/** "Get to know your home" (D-369). */
export type DeepKind = 'fact' | 'facts' | 'quirk' | 'contact' | 'account';

export interface DeepQuestion {
  key: string;
  section: string;
  kind: DeepKind;
  group: string;
  /** The fact's label, the quirk's lead-in, or the contact's trade. */
  label: string;
  question: string;
  example: string;
  /** The catalogue's own choice; see `private_default` for the tick. */
  sensitive: boolean;
  /** Always kept for the sealed volume: Private cannot be unticked. */
  always_sealed: boolean;
  /** What Private starts as for a new answer (what the core applies). */
  private_default: boolean;
  emergency: boolean;
  answered: boolean;
  fact: FactInfo | null;
  account: FactInfo | null;
  facts: FactInfo[];
  notes: { id: string; text: string | null; sensitive: boolean; about: string }[];
  contacts: { id: string; name: string; phone: string | null }[];
}

export interface DeepSection {
  key: string;
  title: string;
  intro: string;
  answered: number;
  total: number;
  questions: DeepQuestion[];
}

export interface DeepQuestions {
  property_name: string;
  can_edit: boolean;
  answered: number;
  total: number;
  sections: DeepSection[];
  rooms: Room[];
  things: Room[];
}

export interface DeepAnswer {
  key: string;
  value?: string;
  account?: string;
  sensitive?: boolean;
  room_id?: string;
  fact_id?: string;
  about_kind?: NoteAbout;
  about_id?: string;
  phone?: string;
  notes?: string;
}

/** Home details (D-368). */
export interface HomeDetails {
  property_id: string;
  home_name: string;
  zip: string | null;
  climate: ClimateInfo | null;
  my_name: string;
  household_name: string;
  time_zone: string;
  household_time_zone: string;
  profile: StoredProfile | null;
  can: {
    /** The ZIP code, the home's name and the answers. */
    home: boolean;
    /** The household's name and the time zone. */
    household: boolean;
    my_name: boolean;
  };
}

export interface ReportSticker extends Sticker {
  /** Already offered by the link's page; only these print. */
  on_link: boolean;
}

export interface ReportStickers {
  link: LinkInfo;
  presets: { key: string; label: string; layout: SheetLayout }[];
  stickers: ReportSticker[];
  /** Things marked private, which never get a sticker here (a count only). */
  private_left_out: number;
}

export interface ContractorJobs {
  contractor_name: string;
  jobs: { task_id: string; task_title: string; link_id: string; url: string | null; expires: string }[];
  message: string | null;
}

export interface AlarmLogRow {
  completion_id: string;
  date: DateStr;
  kind: 'smoke' | 'co';
  kind_label: string;
  alarm: string;
  room: string | null;
  unit_name: string | null;
  task: string;
  result: string | null;
  who: string;
}

export interface AlarmLog {
  property_id: string;
  property_name: string;
  unit_id: string | null;
  unit_name: string | null;
  units: { id: string; name: string; room_ids: string[] }[];
  alarms: number;
  lines: AlarmLogRow[];
  filename: string;
}

// -- floor plans (Phase 8, D-25) ---------------------------------------------

/** Plan millimetres; y points down. */
export interface Point {
  x: number;
  y: number;
}
export type Units = 'imperial' | 'metric';
export type OpeningKind = 'door' | 'window' | 'gap';
export interface Swing {
  hinge: 'a' | 'b';
  side: 'left' | 'right';
}

export interface FloorInfo {
  id: string;
  name: string;
  level: number;
  drawn: boolean;
  rooms: number;
  area_text: string | null;
}

export interface PlanRoom {
  id: string;
  name: string;
  outline: Point[] | null;
  area_mm2: number | null;
  area_text: string | null;
  perimeter_text: string | null;
  label_at: Point | null;
  things: number;
}

export interface PlanWall {
  id: string;
  a: Point;
  b: Point;
  thickness: number;
  length_mm: number;
  length_text: string;
}

export interface PlanOpening {
  id: string;
  wall_id: string;
  kind: OpeningKind;
  offset: number;
  width: number;
  width_text: string;
  swing: Swing | null;
}

export interface PlanPin {
  id: string;
  number: number;
  at: Point;
  item_id: string | null;
  item_name: string | null;
  label: string | null;
  wall_id: string | null;
  sensitive: boolean;
  room_name: string | null;
  fact_id: string | null;
  fact_label: string | null;
}

export interface PlanLabel {
  id: string;
  at: Point;
  text: string | null;
  sensitive: boolean;
}

/** The stored entities of one floor, kept by the editor for undo. */
export interface PlanState {
  walls: unknown[];
  openings: unknown[];
  pins: unknown[];
  labels: unknown[];
  rooms: unknown[];
}

export interface PlanInfo {
  floor: FloorInfo;
  floors: FloorInfo[];
  units: Units;
  rooms: PlanRoom[];
  walls: PlanWall[];
  openings: PlanOpening[];
  pins: PlanPin[];
  labels: PlanLabel[];
  spaces: { outline: Point[]; area_text: string; label_at: Point }[];
  total_area_text: string | null;
  background: {
    attachment_id: string;
    at: Point;
    width: number;
    opacity: number;
    pixel_width: number | null;
    pixel_height: number | null;
  } | null;
  corners: Point[];
  can_edit: boolean;
  state: PlanState;
}

export interface PlanSaved {
  plan: PlanInfo;
  ids: string[];
  moved_to: string | null;
}

// -- sync (Phase 6) ---------------------------------------------------------

export interface SyncStatus {
  /** This build can sync at all. */
  available: boolean;
  enabled: boolean;
  server: string | null;
  role: 'owner' | 'member' | 'limited' | 'recovery' | null;
  last_sync: string | null;
  last_error: string | null;
  last_error_code: string | null;
  clock_warning: string | null;
  clock_ahead: boolean;
  removed: boolean;
  pending_changes: number;
  recovery_confirmed: boolean;
  refused: number;
  /** Changes to the household's devices made on other devices. */
  notices: { at: string | null; text: string }[];
  warnings: string[];
  /** Sync is on, but its sealed keys wait for this phone's own key storage
   * (not unlocked since it started; SH-1). */
  key_waiting: boolean;
  /** This copy came from a backup or another phone, so sync was turned off
   * here (SH-1). Shown until OK (`sync_dismiss_notices`). */
  moved_copy: { text: string; server: string | null; at: string | null } | null;
}

export interface SyncReport {
  pushed_ops: number;
  pulled_ops: number;
  rejected_batches: number;
  refused_future_ops: number;
  files_up: number;
  files_down: number;
  /** This step (or sync) stopped at a clean point; more is to come. */
  unfinished?: boolean;
}

export interface RecoveryKeyOut {
  /** Shown once; never stored on the device. */
  recovery_key: string;
  status: SyncStatus;
}

export interface SyncDevice {
  id: string;
  name: string;
  member: string;
  member_name: string;
  role: 'owner' | 'member' | 'limited';
  this_device: boolean;
  added: string | null;
  last_seen: string | null;
  /** The Home Assistant bridge (D-117). */
  home_assistant: boolean;
  /** An owner marked it in the signed roster as the household's bridge (D-364). */
  bridge?: boolean;
  /** It was the bridge until an owner said "Not our bridge" (D-365). */
  bridge_revoked?: boolean;
}

export interface Invitation {
  code: string;
  server: string;
  qr_text: string;
  qr_svg: string;
  expires: string;
  expires_ms: number;
}

export type PairState =
  | { state: 'waiting' }
  | { state: 'compare'; safety_number: string; other_name: string; other_confirmed: boolean }
  | { state: 'waiting_for_other' }
  | { state: 'done' }
  | { state: 'failed'; reason: string };

// -- the house binder (Phase 5) -------------------------------------------

export type Edition = 'emergency' | 'full' | 'handover' | 'succession';
export type Paper = 'letter' | 'a4';
export type NoteAbout = 'property' | 'room' | 'item';

export interface BinderSection {
  key: string;
  volume: 'main' | 'sealed';
  short: string;
  title: string;
  changed: boolean;
  last_printed: DateStr | null;
  fingerprint: string;
}

export interface EditionInfo {
  edition: Edition;
  label: string;
  description: string;
  has_sealed: boolean;
  last_printed: DateStr | null;
  sections: BinderSection[];
  changed: number;
}

export interface BinderInfo {
  property_name: string;
  editions: EditionInfo[];
  sealed_location: string | null;
  can_print_sealed: boolean;
  /** `years`: 1 or 2 (D-87); missing from older servers means 1. */
  reminder: { task_id: string; active: boolean; years?: number } | null;
  paper: Paper;
}

export interface NoteInfo {
  id: string;
  /** Null when sensitive and only the owner may see it. */
  text: string | null;
  sensitive: boolean;
  at: string;
}

export interface CredentialInfo {
  /** Null when marked sensitive and only the owner may see it. */
  number: string | null;
  expires: DateStr | null;
  state: 'ok' | 'ending_soon' | 'ended' | 'no_date';
}

export interface ContractorInfo {
  id?: string;
  name: string;
  trades: string[];
  phone?: string | null;
  email?: string | null;
  notes?: string | null;
  notes_private: boolean;
  emergency: boolean;
  company?: string | null;
  website?: string | null;
  service_area?: string | null;
  licence?: CredentialInfo | null;
  insurance?: CredentialInfo | null;
  /** The household's own opinion (D-155): never printed or shared. Null for limited members unless an owner allows it. */
  private?: ContractorOpinion | null;
  /** Searches on review sites, opened outside the app (D-156). */
  look_up?: { site: string; label: string; url: string }[];
  jobs?: number;
  /** Minor units in the household's currency. */
  spent?: number;
}

/** What `save_contractor` takes. Absent new fields stay as they were; "" clears. */
export interface ContractorIn {
  id?: string;
  name: string;
  trades: string[];
  phone?: string | null;
  email?: string | null;
  notes?: string | null;
  notes_private: boolean;
  emergency: boolean;
  company?: string;
  website?: string;
  service_area?: string;
  licence_number?: string;
  licence_expires?: string;
  insurance_number?: string;
  insurance_expires?: string;
  /** 1 to 5, 0 clears. */
  private_rating?: number;
  would_hire_again?: 'yes' | 'no' | '';
  private_notes?: string;
}

export interface ContractorOpinion {
  /** The household score: the average of everyone's 1 to 5, one decimal. */
  average: number | null;
  count: number;
  yes: number;
  no: number;
  would_hire_again: boolean;
  /** Your own. */
  rating: number | null;
  my_would_hire_again: boolean | null;
  ratings: {
    member_id: string | null;
    name: string;
    rating: number | null;
    would_hire_again: boolean | null;
    at: string | null;
    mine: boolean;
  }[];
  notes: { id: string | null; by: string | null; at: string | null; text: string; can_remove: boolean }[];
  can_rate: boolean;
}

export interface ContractorSettings {
  limited_see_opinions: boolean;
  can_change: boolean;
}

export interface ContractorJob {
  completion_id: string;
  task_id: string;
  task_title: string;
  at: string;
  item_id: string | null;
  item_name: string | null;
  room_name: string | null;
  costs: { kind: CostKind; minor: number; currency: string }[];
  total: number;
}

export interface ContractorPage {
  contractor: ContractorInfo;
  jobs: ContractorJob[];
  currency: string;
  attachments: AttachmentInfo[];
}

export interface BinderReceipt {
  property: string;
  edition: Edition;
  volume: 'main' | 'sealed';
  printed_on: DateStr;
  sections: Record<string, string>;
}

export interface BinderPdfArgs {
  edition: Edition;
  volume?: 'main' | 'sealed';
  sections?: string[];
  only_changed?: boolean;
  include_costs?: boolean;
  include_notes?: boolean;
  paper?: Paper;
  record?: boolean;
  /** Only while it is on screen at setup: printed on the sealed volume. */
  recovery_key?: string;
}

export type AboutKind = 'item' | 'completion' | 'fact' | 'contractor' | 'floor' | 'inspection';

// -- Phase 12: landlord depth ------------------------------------------------

export interface UnitInfo {
  id: string;
  name: string;
  room_ids: string[];
}

export interface PropertyFull {
  id: string;
  name: string;
  address: string | null;
  time_zone: string;
  units: UnitInfo[];
  rooms: Room[];
  things: number;
  has_profile: boolean;
}

export interface PortfolioRow {
  id: string;
  name: string;
  units: number;
  things: number;
  due: number;
  overdue: number;
  due_soon: number;
  next_due: DateStr | null;
  open_reports: number;
  urgent_reports: number;
  spend_this_year: number;
  warranties_ending: number;
  recalls: number;
  summary: string;
}

export interface Portfolio {
  year: number;
  currency: string;
  properties: PortfolioRow[];
}

export interface PropertyYear {
  property: string;
  property_name: string;
  total: number;
  by_category: [CostCategory, number][];
  by_contractor: [string, number][];
  /** Spend per unit, then "Shared or whole building" (D-326); empty without units. */
  by_unit?: [string, number][];
  jobs: number;
}

export interface CostReport {
  year: number;
  years: number[];
  currency: string;
  properties: PropertyYear[];
  total: number;
  filename: string;
}

export type LinkKind = 'report' | 'job';
export type Urgency = 'emergency' | 'soon' | 'whenever';
export type ReportStatus = 'new' | 'seen' | 'scheduled' | 'done' | 'closed';

export interface LinkInfo {
  /** For a stopped link: whether the server has stopped it too. */
  stop_on_server: 'done' | 'pending' | 'other_server' | null;
  /** The sync server the link lives on. */
  server: string;
  id: string;
  kind: LinkKind;
  label: string;
  property_id: string;
  property_name: string;
  unit_name: string | null;
  task_id: string | null;
  task_title: string | null;
  contractor_name: string | null;
  url: string | null;
  /** Made by a test build before link pages were signed: it no longer
   * opens and has to be made again. */
  needs_remaking: boolean;
  qr_svg: string | null;
  created_at: string;
  expires: string;
  revoked_at: string | null;
  active: boolean;
  reports: number;
  open_reports: number;
  /** Lasts until move-out: renewed by the household, ended by a move-out inspection (D-328). */
  until_move_out?: boolean;
  /** Made for "Report a problem" stickers (D-358). */
  stickers?: boolean;
  shares: {
    title: string;
    areas?: string[];
    emergency?: [string, string][];
    note?: string | null;
    job?: { title: string; place?: string | null; steps?: string[]; notes?: string | null; needs?: string[]; photos?: string[] } | null;
  };
}

export interface LinkOptions {
  property_id: string;
  title: string;
  areas: string[];
  emergency: { label: string; phone: string; from: string }[];
  sync_ready: boolean;
  server: string | null;
}

export interface LinksCheck {
  new_reports: number;
  refused: number;
  replies_sent: number;
  error: string | null;
}

export interface ReportRow {
  id: string;
  kind: LinkKind;
  link_label: string;
  property_name: string;
  unit_id?: string | null;
  unit_name: string | null;
  received_at: string;
  area: string | null;
  urgency: Urgency;
  text: string;
  photos: number;
  done: boolean;
  status: ReportStatus;
  status_label: string;
  task_id: string | null;
  /** The thing it is about, when sent from a sticker (D-352). */
  item_id?: string | null;
  item_name?: string | null;
}

export interface ReportDetail extends ReportRow {
  name: string | null;
  contact: string | null;
  contact_pref: 'text' | 'call' | 'email' | 'link_only' | null;
  photo_ids: string[];
  replies: { at: string; by_name: string; status_label: string | null; text: string }[];
  task_title: string | null;
  completion_id: string | null;
  job_task_id: string | null;
  contractor_name: string | null;
  link_active: boolean;
}

export type InspectionKind = 'move_in' | 'move_out' | 'routine';
export type Condition = 'good' | 'fair' | 'poor' | 'damaged' | 'none';

export interface InspectionEntry {
  label: string;
  condition?: Condition | null;
  note?: string;
  photos?: string[];
}

export interface InspectionRoom {
  name: string;
  room?: string | null;
  entries: InspectionEntry[];
}

export interface InspectionRow {
  id: string;
  kind: InspectionKind;
  kind_label: string;
  property_name: string;
  unit_name: string | null;
  date: DateStr;
  tenant: string | null;
  signed: number;
  lines: number;
  checked: number;
  compare_to: string | null;
}

export interface CompareRow {
  room: string;
  label: string;
  before: Condition | null;
  before_note: string;
  after: Condition | null;
  after_note: string;
  worse: boolean;
  changed: boolean;
}

export interface InspectionFull extends InspectionRow {
  inspection: {
    id: string;
    property: string;
    unit?: string | null;
    kind: InspectionKind;
    date: DateStr;
    tenant?: string | null;
    rooms: InspectionRoom[];
    signatures?: { name: string; role: string; date: DateStr }[];
    notes?: string | null;
    compare_to?: string | null;
  };
  compare: CompareRow[];
  before_date: DateStr | null;
  filename: string;
}

/** Commands that send a file's bytes too: [arguments, result]. */
export interface UploadCommands {
  attach: [
    { about_kind: AboutKind; about_id: string; kind?: AttachmentKind; name?: string; sensitive?: boolean },
    AttachmentInfo,
  ];
  scan_label: [None, { texts: string[]; items: ItemRow[] }];
  read_label: [None, LabelRead];
  /** AI label reading on Housewright hosting (D-211): the one photo. */
  read_label_ai: [{ media_type?: string }, LabelRead];
  restore_backup: [None, Status];
  /** A downloaded library bundle, checked against its release note. */
  library_import: [{ manifest: string }, LibraryStatus];
  /** A manual PDF downloaded from one of the thing's family's links. */
  attach_manual: [{ item_id: string; url: string }, AttachmentInfo];
}

// -- bringing old records in (D-318) -------------------------------------------

export type HistoryOutcome =
  | { kind: 'completion'; task: string; task_title: string }
  | { kind: 'note_on_thing'; item: string; thing_name: string }
  | { kind: 'note_on_house' }
  | { kind: 'already_recorded' }
  | { kind: 'skipped'; reason: string };

export interface HistoryRow {
  line: number;
  date: DateStr | null;
  date_text: string;
  what: string;
  thing: string | null;
  cost_minor: number | null;
  notes: string[];
  outcome: HistoryOutcome;
}

export interface HistoryPreview {
  rows: HistoryRow[];
  completions: number;
  notes: number;
  already: number;
  skipped: number;
  extra_columns: string[];
}

// -- search (D-320) -------------------------------------------------------------

export interface SearchHit {
  kind: 'thing' | 'task' | 'job' | 'contractor' | 'fact' | 'note';
  id: string;
  title: string;
  detail: string;
  /** Route without "#/": thing/<id>, task/<id>, contractor/<id>, home. */
  open: string;
}

/** Commands that return bytes: their arguments. */
export interface DownloadCommands {
  attachment_file: { id: string; thumb?: boolean };
  full_backup: None;
  label_sheet_pdf: { item_ids?: string[]; preset?: string; layout?: SheetLayout; link_id?: string };
  binder_pdf: BinderPdfArgs;
  /** The Typst source, photos and receipt for one PDF (the web typesets it in a separate module). */
  binder_bundle: BinderPdfArgs;
  /** The insurance inventory (Phase 9). */
  insurance_pdf: InsuranceArgs;
  insurance_bundle: InsuranceArgs;
  insurance_csv: InsuranceArgs;
  /** One tax year's costs as a spreadsheet (Phase 12). */
  costs_csv: { year?: number; property_id?: string };
  inspection_pdf: { id: string; paper?: Paper };
  inspection_bundle: { id: string; paper?: Paper };
  /** One task as a calendar event: its next due date, or a picked day and time (P6). */
  task_ics: { id: string; date?: string; time?: string };
  /** Every switched-on task over the coming months (R12). */
  calendar_ics: { months?: number; mine?: boolean };
  /** The smoke and CO alarm log as a spreadsheet (D-329). */
  alarm_log_csv: { property_id?: string; unit_id?: string };
}

export const UPLOAD_COMMANDS: (keyof UploadCommands)[] = [
  'attach',
  'scan_label',
  'read_label',
  'restore_backup',
  'library_import',
  'attach_manual',
  'read_label_ai',
];
export const DOWNLOAD_COMMANDS: (keyof DownloadCommands)[] = [
  'attachment_file',
  'full_backup',
  'label_sheet_pdf',
  'binder_pdf',
  'binder_bundle',
  'insurance_pdf',
  'insurance_bundle',
  'insurance_csv',
  'costs_csv',
  'inspection_pdf',
  'inspection_bundle',
  'task_ics',
  'calendar_ics',
  'alarm_log_csv',
];

export type Command = keyof Commands;

export const COMMANDS: Command[] = [
  'status',
  'init',
  'today',
  'mark_seen',
  'task',
  'complete',
  'annotate',
  'void_completion',
  'snooze_options',
  'snooze',
  'quick_move',
  'review',
  'set_active',
  'items',
  'item',
  'rooms',
  'add_room',
  'members',
  'templates',
  'add_from_template',
  'start_small',
  'history',
  'set_reminder_prefs',
  'reminder_plan',
  'test_reminder',
  'lock_screen_hidden',
  'set_lock_screen_hidden',
  'export',
  'import',
  'climate_lookup',
  'profile',
  'onboard',
  'starting_plan',
  'all_suggested',
  'answer_suggestion',
  'intensity',
  'set_intensity',
  'was_due',
  'decide_interval',
  'notify_channels',
  'notify_save',
  'notify_remove',
  'notify_test',
  'history_import_preview',
  'history_import',
  'search',
  'set_member_helper',
  'attachments',
  'delete_attachment',
  'update_item',
  'add_field',
  'remove_field',
  'reveal_field',
  'add_details',
  'facts',
  'save_fact',
  'delete_fact',
  'reveal_fact',
  'costs',
  'set_currency',
  'label_sheet',
  'find_label',
  'binder',
  'set_sealed_location',
  'set_binder_reminder',
  'set_paper',
  'record_binder_print',
  'notes',
  'add_note',
  'delete_note',
  'contractors',
  'save_contractor',
  'delete_contractor',
  'contractor',
  'warranties',
  'recalls',
  'set_recalls',
  'recall_import',
  'recall_check',
  'recalls_enabled',
  'dismiss_recall',
  'undismiss_recall',
  'insurance',
  'inventory',
  'add_belonging',
  'rate_contractor',
  'add_contractor_note',
  'remove_contractor_note',
  'contractor_settings',
  'set_contractor_settings',
  'floors',
  'save_floor',
  'delete_floor',
  'floor_plan',
  'save_room_shape',
  'remove_room_shape',
  'save_walls',
  'delete_wall',
  'save_opening',
  'delete_opening',
  'save_pin',
  'delete_pin',
  'save_label',
  'delete_label',
  'set_background',
  'set_units',
  'plan_restore',
  'sync_status',
  'sync_check_server',
  'sync_setup',
  'sync_confirm_recovery',
  'sync_now',
  'sync_step',
  'sync_devices',
  'sync_invite',
  'sync_invite_poll',
  'sync_invite_confirm',
  'sync_invite_cancel',
  'sync_join',
  'sync_join_poll',
  'sync_join_confirm',
  'sync_restore',
  'sync_remove_device',
  'sync_set_bridge',
  'sync_new_recovery_key',
  'sync_stop',
  'sync_dismiss_notices',
  'sync_move_server',
  'hosting_info',
  'hosting_status',
  'hosting_signin_start',
  'hosting_signin_poll',
  'hosting_start',
  'hosting_checkout',
  'hosting_blocks',
  'hosting_portal',
  'hosting_cancel',
  'hosting_resume',
  'hosting_download',
  'hosting_delete_account',
  'hosting_signout',
  'hosting_page_check',
  'hosting_page_trust_again',
  'hosting_banner',
  'extras_status',
  'extras_set',
  'extras_add_destination',
  'extras_verify',
  'extras_remove',
  'extras_upload_reminders',
  'library',
  'library_set_updates',
  'library_check',
  'library_reset',
  'library_match',
  'library_families',
  'library_family',
  'set_family',
  'choose_guidance',
  'manual_source',
  'supplies',
  'supply_types',
  'supply_suggest',
  'tools_supplies',
  'save_supply',
  'update_supply',
  'delete_supply',
  'shopping_list',
  'shopping_bought',
  'shopping_undo',
  'set_shopping_days',
  'snooze_store_trip',
  'use_supplies',
  'properties',
  'add_property',
  'save_property',
  'set_current_property',
  'portfolio',
  'cost_report',
  'share_links',
  'link_options',
  'create_report_link',
  'create_job_link',
  'revoke_link',
  'extend_link',
  'links_check',
  'links_status',
  'reports',
  'report',
  'report_status',
  'report_to_task',
  'confirm_job',
  'delete_report',
  'inspections',
  'new_inspection',
  'inspection',
  'save_inspection',
  'sign_inspection',
  'delete_inspection',
  'contractor_jobs',
  'alarm_log',
  'report_stickers',
  'prepare_report_stickers',
  'remove_report_stickers',
  'home_details',
  'set_zip',
  'set_my_name',
  'set_household_name',
  'set_time_zone',
  'deep_questions',
  'deep_answer',
];

// -- Housewright hosting (Phase 11) -------------------------------------------

export interface HostingInfo {
  seller: string;
  trial_days: number;
  trial_gb: number;
  paid_gb: number;
  block_gb: number;
  read_only_days: number;
  prices: { id: 'month' | 'year' | 'block' | 'texts' | 'labels'; label: string }[];
  caps: { texts: number; labels: number; trial_texts: number; trial_labels: number; texts_topup: number; labels_topup: number };
  push_key?: string;
  privacy_url: string;
  terms_url: string;
}

export interface UsageView {
  month: string;
  texts_used: number;
  texts_cap: number;
  texts_topup_left: number;
  labels_used: number;
  labels_cap: number;
  labels_topup_left: number;
  texts_fell_back: boolean;
  resets_ms: number;
}

export interface PlanView {
  state: 'none' | 'trial' | 'active' | 'past_due' | 'read_only' | 'deleted';
  period?: 'month' | 'year';
  trial_ends_ms?: number;
  ends_ms?: number;
  read_only_since_ms?: number;
  delete_at_ms?: number;
  used_bytes: number;
  quota_bytes: number;
  blocks: number;
  usage: UsageView;
  extras: string[];
}

export interface PageCheck {
  matches: boolean;
  how: 'same_as_app' | 'signed_release' | 'differs' | 'older_than_seen';
  served_digest: string;
  app_digest: string;
  differing: string[];
  release: number;
  /** A genuine but older release than this device has seen from this server. */
  rolled_back: boolean;
  /** The release number the server serves (0 when not a genuine release). */
  served_release: number;
  /** The newest release this device has accepted from this server. */
  seen_release: number;
}

export interface HostingStatus {
  available: boolean;
  hosted: boolean;
  server: string | null;
  signed_in: boolean;
  email: string | null;
  signin_pending: boolean;
  account: { email: string; plan: PlanView; household_ready: boolean } | null;
  plan: PlanView | null;
  banner: string | null;
  page_check: PageCheck | null;
  error: string | null;
}

export type ExtraName = 'email_reminders' | 'push_reminders' | 'text_reminders' | 'ai_labels';

export interface Disclosure {
  extra: ExtraName;
  title: string;
  summary: string;
  shared: string[];
  not_shared: string[];
  processors: string[];
  off: string;
  allowance: string | null;
}

export interface Destination {
  id: string;
  channel: 'email' | 'sms' | 'push';
  shown: string;
  include_title: boolean;
  verified: boolean;
}

export interface ExtrasStatus {
  hosted: boolean;
  owner: boolean;
  on: ExtraName[];
  disclosure_version: number;
  disclosures: Disclosure[];
  destinations: Destination[];
  usage: UsageView | null;
  state: PlanView['state'] | null;
  /** Texts and AI label reading need a paid plan (D-221). */
  paid: boolean;
  push_key: string | null;
}

export interface PushSubscriptionKeys {
  endpoint: string;
  p256dh: string;
  auth: string;
}

/** How thorough the plan is (D-325). */
export type Intensity = 'relaxed' | 'standard' | 'thorough';
export interface IntensityOut {
  level: Intensity;
  /** Tasks whose interval changed. */
  changed: number;
  /** Tasks left alone because the person set the interval. */
  kept: number;
}

/** "Was it due?" after Done (D-340). */
export type WasDue = 'could_wait' | 'about_right' | 'overdue';
export interface IntervalSuggestion {
  /** "4 months". */
  every: string;
  /** "3 months". */
  now: string;
  longer: boolean;
  answers: number;
}

/** Reminders to other apps (D-341 to D-352). */
export type NotifyService = 'ntfy' | 'gotify' | 'telegram' | 'discord' | 'slack' | 'matrix' | 'pushover' | 'webhook';
export interface NotifySender {
  id: string;
  name: string;
  this_device: boolean;
}
export interface NotifyChannelOut {
  id: string;
  person: string;
  person_name: string;
  service: NotifyService;
  service_name: string;
  label: string;
  no_details: boolean;
  paused: boolean;
  sender: string;
  sender_name: string;
  sender_known: boolean;
  /** An owner said the sender is not the household's bridge (D-365). */
  sender_revoked?: boolean;
  this_device_sends: boolean;
  has_details: boolean;
  /** Who sealed the details: "Ana (Ana's phone)", or "a device no longer in the household". */
  set_up_by: string;
  status?: { last_sent?: string; problem?: string; problem_since?: string };
  test_waiting: boolean;
  test?: { at: string; ok: boolean; words: string };
}
export interface NotifyOverview {
  sync_on: boolean;
  senders: NotifySender[];
  /** Bridges too old to send (they do not say they can): not offered (D-363). */
  old_senders?: NotifySender[];
  channels: NotifyChannelOut[];
  lock_screen_hidden: boolean;
}
export interface NotifySaveArgs {
  id?: string;
  person?: string;
  label: string;
  no_details?: boolean;
  paused?: boolean;
  sender: string;
  /** `{service, ...fields}`; leave out when editing to keep what is sealed. */
  settings?: { service: NotifyService } & Record<string, string>;
}
export interface SavedChannel {
  channel: NotifyChannelOut;
  warnings: string[];
}
