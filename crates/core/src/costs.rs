//! Costs (D-27): what maintenance cost, per thing, per property and per
//! calendar year. Costs are optional and added after Done (P1), as
//! [`CompletionDetail`] records; a completion's own `cost` (older data or
//! another program) counts as "other".

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde::Serialize;

use crate::error::Result;
use crate::ids::{CompletionId, ItemId, PropertyId};
use crate::model::{
    Completion, CompletionDetail, CostCategory, CostKind, CostLine, Household, Item, Money,
    Property, Task,
};
use crate::schedule::civil_date;
use crate::store::Store;

/// Amounts in minor units, split by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Split {
    pub parts: i64,
    pub labour: i64,
    pub contractor: i64,
    pub other: i64,
    pub total: i64,
}

impl Split {
    fn add(&mut self, kind: CostKind, minor: i64) {
        match kind {
            CostKind::Parts => self.parts += minor,
            CostKind::Labour => self.labour += minor,
            CostKind::Contractor => self.contractor += minor,
            CostKind::Other => self.other += minor,
        }
        self.total += minor;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row<K> {
    pub key: K,
    pub label: String,
    pub split: Split,
    /// How many completions had a cost.
    pub jobs: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CostSummary {
    pub currency: String,
    pub total: Split,
    pub by_year: Vec<Row<i16>>,
    pub by_item: Vec<Row<Option<ItemId>>>,
    pub by_property: Vec<Row<PropertyId>>,
    /// Lines in another currency, left out of the sums rather than mixed in.
    pub other_currency_lines: usize,
}

/// The cost lines that count for one completion: the latest detail that
/// set costs wins (a correction is a newer detail); otherwise the
/// completion's own cost.
pub fn effective_costs(c: &Completion, details: &[CompletionDetail]) -> Vec<CostLine> {
    let latest = details
        .iter()
        .filter(|d| d.completion == c.id && d.costs.is_some())
        .max_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)));
    match latest {
        Some(d) => d.costs.clone().unwrap_or_default(),
        None => c
            .cost
            .clone()
            .map(|amount| {
                vec![CostLine {
                    kind: CostKind::Other,
                    amount,
                }]
            })
            .unwrap_or_default(),
    }
}

/// Completions that still count (not voided, not voiding records).
pub(crate) fn effective(all: Vec<Completion>) -> Vec<Completion> {
    let voided: Vec<CompletionId> = all.iter().filter_map(|c| c.voids).collect();
    all.into_iter()
        .filter(|c| c.voids.is_none() && !voided.contains(&c.id))
        .collect()
}

/// Sum every cost in the household.
pub fn summarise(store: &Store) -> Result<CostSummary> {
    let household: Household = store.household()?;
    let currency = household.currency().to_string();
    let props: BTreeMap<PropertyId, Property> = store
        .list::<Property>()?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let tasks: BTreeMap<_, Task> = store
        .list::<Task>()?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let items: BTreeMap<ItemId, Item> = store
        .list::<Item>()?
        .into_iter()
        .map(|i| (i.id, i))
        .collect();
    let details: Vec<CompletionDetail> = store.list()?;
    let mut total = Split::default();
    let mut by_year: BTreeMap<i16, (Split, usize)> = BTreeMap::new();
    let mut by_item: BTreeMap<Option<ItemId>, (Split, usize)> = BTreeMap::new();
    let mut by_prop: BTreeMap<PropertyId, (Split, usize)> = BTreeMap::new();
    let mut other_currency_lines = 0;
    for c in effective(store.list::<Completion>()?) {
        let Some(task) = tasks.get(&c.task) else {
            continue;
        };
        let lines = effective_costs(&c, &details);
        let lines: Vec<&CostLine> = lines
            .iter()
            .filter(|l| {
                let same = l.amount.currency == currency;
                if !same {
                    other_currency_lines += 1;
                }
                same
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        let tz = props
            .get(&task.property)
            .and_then(|p| TimeZone::get(&p.time_zone).ok())
            .unwrap_or(TimeZone::UTC);
        let year = civil_date(c.at, &tz).year();
        for entry in [
            by_year.entry(year).or_default(),
            by_item.entry(task.item).or_default(),
            by_prop.entry(task.property).or_default(),
        ] {
            for l in &lines {
                entry.0.add(l.kind, l.amount.minor);
            }
            entry.1 += 1;
        }
        for l in &lines {
            total.add(l.kind, l.amount.minor);
        }
    }
    let mut by_item: Vec<Row<Option<ItemId>>> = by_item
        .into_iter()
        .map(|(k, (split, jobs))| Row {
            key: k,
            label: k
                .and_then(|i| items.get(&i).map(|i| i.name.clone()))
                .unwrap_or_else(|| "Not about one thing".into()),
            split,
            jobs,
        })
        .collect();
    by_item.sort_by(|a, b| {
        b.split
            .total
            .cmp(&a.split.total)
            .then(a.label.cmp(&b.label))
    });
    Ok(CostSummary {
        currency,
        total,
        by_year: by_year
            .into_iter()
            .rev()
            .map(|(k, (split, jobs))| Row {
                key: k,
                label: k.to_string(),
                split,
                jobs,
            })
            .collect(),
        by_item,
        by_property: by_prop
            .into_iter()
            .map(|(k, (split, jobs))| Row {
                key: k,
                label: props
                    .get(&k)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "A home".into()),
                split,
                jobs,
            })
            .collect(),
        other_currency_lines,
    })
}

/// One completion's costs, as a line of a landlord's yearly report
/// (D-183). Every amount is in the household's currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LedgerLine {
    pub date: jiff::civil::Date,
    pub year: i16,
    pub property: PropertyId,
    pub property_name: String,
    /// The unit the job was for (D-326), by name; none for a shared room
    /// or a house.
    pub unit: Option<String>,
    pub task: String,
    pub thing: Option<String>,
    pub category: CostCategory,
    pub contractor: Option<String>,
    pub split: Split,
    /// Confirmed from a contractor's job link.
    pub via_link: bool,
}

/// What a completion's costs count as: the latest detail that says,
/// otherwise the task's default, otherwise maintenance.
pub fn effective_category(
    c: &Completion,
    task: &Task,
    details: &[CompletionDetail],
) -> CostCategory {
    details
        .iter()
        .filter(|d| d.completion == c.id && d.category.is_some())
        .max_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)))
        .and_then(|d| d.category)
        .or(task.cost_category)
        .unwrap_or_default()
}

/// Every completion with a cost, oldest first.
pub fn ledger(store: &Store) -> Result<Vec<LedgerLine>> {
    let household: Household = store.household()?;
    let currency = household.currency().to_string();
    let props: BTreeMap<PropertyId, Property> = store
        .list::<Property>()?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let tasks: BTreeMap<_, Task> = store
        .list::<Task>()?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let items: BTreeMap<ItemId, Item> = store
        .list::<Item>()?
        .into_iter()
        .map(|i| (i.id, i))
        .collect();
    let contractors: BTreeMap<_, crate::model::Contractor> = store
        .list::<crate::model::Contractor>()?
        .into_iter()
        .map(|c| (c.id, c))
        .collect();
    let details: Vec<CompletionDetail> = store.list()?;
    let mut out = Vec::new();
    for c in effective(store.list::<Completion>()?) {
        let Some(task) = tasks.get(&c.task) else {
            continue;
        };
        let mut split = Split::default();
        for l in effective_costs(&c, &details) {
            if l.amount.currency == currency {
                split.add(l.kind, l.amount.minor);
            }
        }
        if split.total == 0 {
            continue;
        }
        let tz = props
            .get(&task.property)
            .and_then(|p| TimeZone::get(&p.time_zone).ok())
            .unwrap_or(TimeZone::UTC);
        let date = civil_date(c.at, &tz);
        let contractor = crate::contractors::effective_contractor(&c, &details)
            .or(task.contractor)
            .and_then(|id| contractors.get(&id))
            .map(|k| match &k.company {
                Some(co) if !co.trim().is_empty() => format!("{} ({co})", k.name),
                _ => k.name.clone(),
            });
        out.push(LedgerLine {
            date,
            year: date.year(),
            property: task.property,
            property_name: props
                .get(&task.property)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "A home".into()),
            unit: props.get(&task.property).and_then(|p| {
                crate::landlord::unit_of(
                    p,
                    task,
                    task.item.and_then(|i| items.get(&i)).and_then(|i| i.room),
                )
                .map(|u| u.name.clone())
            }),
            task: task.title.clone(),
            thing: task
                .item
                .and_then(|i| items.get(&i))
                .map(|i| i.name.clone()),
            category: effective_category(&c, task, &details),
            contractor,
            split,
            via_link: c.via_link.is_some(),
        });
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.task.cmp(&b.task)));
    Ok(out)
}

/// One property's year.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PropertyYear {
    pub property: PropertyId,
    pub property_name: String,
    pub total: i64,
    /// Maintenance, repairs, improvements (always all three, in that order).
    pub by_category: Vec<(CostCategory, i64)>,
    /// Contractor spend, largest first ("Not a contractor" for the rest).
    pub by_contractor: Vec<(String, i64)>,
    /// Spend per unit, in unit name order, then "Shared or whole
    /// building" for the rest (D-326). Empty for a property with no units.
    #[serde(default)]
    pub by_unit: Vec<(String, i64)>,
    pub jobs: usize,
}

/// What a property's costs outside any unit are called in the report.
pub const SHARED_COSTS: &str = "Shared or whole building";

/// A year's costs per property, per category and per contractor.
pub fn year_report(
    lines: &[LedgerLine],
    year: i16,
    property: Option<PropertyId>,
) -> Vec<PropertyYear> {
    let mut map: BTreeMap<PropertyId, PropertyYear> = BTreeMap::new();
    for l in lines
        .iter()
        .filter(|l| l.year == year && property.is_none_or(|p| p == l.property))
    {
        let e = map.entry(l.property).or_insert_with(|| PropertyYear {
            property: l.property,
            property_name: l.property_name.clone(),
            total: 0,
            by_category: CostCategory::ALL.iter().map(|c| (*c, 0)).collect(),
            by_contractor: vec![],
            by_unit: vec![],
            jobs: 0,
        });
        e.total += l.split.total;
        e.jobs += 1;
        if let Some(c) = e.by_category.iter_mut().find(|(c, _)| *c == l.category) {
            c.1 += l.split.total;
        }
        if let Some(name) = &l.contractor {
            match e.by_contractor.iter_mut().find(|(n, _)| n == name) {
                Some(x) => x.1 += l.split.total,
                None => e.by_contractor.push((name.clone(), l.split.total)),
            }
        }
        let unit = l.unit.clone().unwrap_or_else(|| SHARED_COSTS.to_string());
        match e.by_unit.iter_mut().find(|(n, _)| *n == unit) {
            Some(x) => x.1 += l.split.total,
            None => e.by_unit.push((unit, l.split.total)),
        }
    }
    let mut v: Vec<PropertyYear> = map.into_values().collect();
    for p in &mut v {
        p.by_contractor
            .sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        // Only a property whose costs name a unit gets the breakdown.
        if p.by_unit.iter().all(|(n, _)| n == SHARED_COSTS) {
            p.by_unit.clear();
        }
        p.by_unit.sort_by(|a, b| {
            (a.0 == SHARED_COSTS)
                .cmp(&(b.0 == SHARED_COSTS))
                .then(a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
    }
    v.sort_by(|a, b| {
        a.property_name
            .to_lowercase()
            .cmp(&b.property_name.to_lowercase())
    });
    v
}

/// The years that have costs, newest first.
pub fn years(lines: &[LedgerLine]) -> Vec<i16> {
    let mut y: Vec<i16> = lines.iter().map(|l| l.year).collect();
    y.sort_unstable();
    y.dedup();
    y.reverse();
    y
}

/// A spreadsheet of one year's costs (D-183): one row per job, plain
/// categories, amounts as decimals. Fields that could start a formula in
/// a spreadsheet are prefixed with an apostrophe (CSV injection).
pub fn year_csv(
    lines: &[LedgerLine],
    year: i16,
    property: Option<PropertyId>,
    currency: &str,
) -> String {
    let mut out = String::from(
        "Date,Property,Unit,Category,Task,Thing,Contractor,Parts,Labour,Contractor charges,Other,Total,Currency,Recorded via link\r\n",
    );
    for l in lines
        .iter()
        .filter(|l| l.year == year && property.is_none_or(|p| p == l.property))
    {
        let cells = [
            l.date.to_string(),
            l.property_name.clone(),
            l.unit.clone().unwrap_or_default(),
            l.category.label().to_string(),
            l.task.clone(),
            l.thing.clone().unwrap_or_default(),
            l.contractor.clone().unwrap_or_default(),
            decimal(l.split.parts),
            decimal(l.split.labour),
            decimal(l.split.contractor),
            decimal(l.split.other),
            decimal(l.split.total),
            currency.to_string(),
            if l.via_link {
                "yes".into()
            } else {
                String::new()
            },
        ];
        let row: Vec<String> = cells.iter().map(|c| csv_cell(c)).collect();
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

fn decimal(minor: i64) -> String {
    format!("{}.{:02}", minor / 100, (minor % 100).abs())
}

/// One CSV cell: quoted when needed; a leading `= + - @` (or tab or
/// carriage return) gets an apostrophe so a spreadsheet shows it as text.
pub fn csv_cell(s: &str) -> String {
    let mut v = s.to_string();
    let numeric = !v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
    if !numeric && v.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// Parse a typed amount ("12", "12.5", "$1,299.99") into minor units for a
/// two-decimal currency. Negative amounts and more than two decimals are
/// refused.
pub fn parse_amount(text: &str) -> Option<i64> {
    let t: String = text
        .trim()
        .chars()
        .filter(|c| !matches!(c, '$' | ',' | ' ' | '€' | '£'))
        .collect();
    if t.is_empty() || t.starts_with('-') {
        return None;
    }
    let (whole, frac) = match t.split_once('.') {
        Some((w, f)) => (w, f),
        None => (t.as_str(), ""),
    };
    if frac.len() > 2
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
        || (whole.is_empty() && frac.is_empty())
    {
        return None;
    }
    let w: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let f: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse().ok()?,
    };
    w.checked_mul(100)?.checked_add(f)
}

/// Write minor units back out: `129999` -> `"1,299.99"`.
pub fn format_amount(minor: i64) -> String {
    let neg = minor < 0;
    let m = minor.unsigned_abs();
    let whole = (m / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{:02}", if neg { "-" } else { "" }, m % 100)
}

pub fn money(minor: i64, currency: &str) -> Money {
    Money {
        minor,
        currency: currency.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("12"), Some(1200));
        assert_eq!(parse_amount("12.5"), Some(1250));
        assert_eq!(parse_amount("$1,299.99"), Some(129999));
        assert_eq!(parse_amount(".99"), Some(99));
        assert_eq!(parse_amount("1.999"), None);
        assert_eq!(parse_amount("-4"), None);
        assert_eq!(parse_amount("abc"), None);
        assert_eq!(parse_amount(""), None);
        assert_eq!(format_amount(129999), "1,299.99");
        assert_eq!(format_amount(5), "0.05");
        assert_eq!(format_amount(100000000), "1,000,000.00");
    }

    #[test]
    fn csv_cells_cannot_start_formulas() {
        assert_eq!(csv_cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_cell("+1"), "'+1");
        assert_eq!(csv_cell("-12.50"), "-12.50");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(decimal(12345), "123.45");
    }
}
