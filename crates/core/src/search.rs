//! Search across everything (D-320; the DIY veteran in the feature review:
//! "where did I write the part number for the well pump?").
//!
//! Every word typed must appear (in any order, any case) in what a result is
//! about. Values marked private (D-41) are never searched or shown: a
//! result's text is built only from what the list screens already show. A
//! limited member (D-98) finds only their own tasks and the things those
//! are about.

use serde::Serialize;

use crate::Result;
use crate::ids::*;
use crate::model::*;
use crate::store::Store;

/// The most results one search returns.
pub const MAX_HITS: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HitKind {
    Thing,
    Task,
    Job,
    Contractor,
    Fact,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub kind: HitKind,
    pub id: String,
    pub title: String,
    /// One line of context ("Carrier 59SC5A060E17", "Done Mar 14, 2026").
    pub detail: String,
    /// Where tapping it goes: `thing/<id>`, `task/<id>`, `contractor/<id>`,
    /// `home` (facts), or the note's thing.
    pub open: String,
}

fn words(q: &str) -> Vec<String> {
    q.split_whitespace()
        .map(|w| w.to_lowercase())
        .filter(|w| !w.is_empty())
        .take(8)
        .collect()
}

fn matches(words: &[String], hay: &[&str]) -> bool {
    let hay = hay.join(" ").to_lowercase();
    !words.is_empty() && words.iter().all(|w| hay.contains(w.as_str()))
}

fn normal(f: &Option<Flagged<String>>) -> Option<&str> {
    f.as_ref()
        .filter(|f| f.sensitivity != Sensitivity::Sensitive)
        .map(|f| f.value.as_str())
}

/// Search the property in view (`None`: every property) as `viewer` sees it.
pub fn search(
    store: &Store,
    viewer: MemberId,
    property: Option<PropertyId>,
    q: &str,
) -> Result<Vec<Hit>> {
    let w = words(q);
    if w.iter().map(String::len).sum::<usize>() < 2 {
        return Ok(vec![]);
    }
    let limited = store
        .get::<Member>(&viewer.to_string())?
        .is_some_and(|m| m.role == Role::Limited);
    let here = |p: PropertyId| property.is_none_or(|x| x == p);
    let tasks: Vec<Task> = store
        .list::<Task>()?
        .into_iter()
        .filter(|t| here(t.property) && (!limited || t.owner == viewer))
        .collect();
    let items: Vec<Item> = store
        .list::<Item>()?
        .into_iter()
        .filter(|i| here(i.property))
        .filter(|i| !limited || tasks.iter().any(|t| t.item == Some(i.id)))
        .collect();
    let item_name = |id: Option<ItemId>| {
        id.and_then(|id| items.iter().find(|i| i.id == id))
            .map(|i| i.name.clone())
    };
    let mut hits = Vec::new();

    for i in &items {
        let private = i.sensitivity == Sensitivity::Sensitive;
        let make = i.make.clone().unwrap_or_default();
        let model = i.model.clone().unwrap_or_default();
        let serial = if private {
            ""
        } else {
            i.serial
                .as_ref()
                .filter(|s| s.sensitivity != Sensitivity::Sensitive)
                .map(|s| s.value.as_str())
                .unwrap_or("")
        };
        let place = if private {
            None
        } else {
            normal(&i.location_note)
        };
        if matches(&w, &[&i.name, &make, &model, serial, place.unwrap_or("")]) {
            hits.push(Hit {
                kind: HitKind::Thing,
                id: i.id.to_string(),
                title: i.name.clone(),
                detail: [make.as_str(), model.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
                open: format!("thing/{}", i.id),
            });
        }
    }
    for t in &tasks {
        let thing = item_name(t.item).unwrap_or_default();
        if matches(&w, &[&t.title, &thing]) {
            hits.push(Hit {
                kind: HitKind::Task,
                id: t.id.to_string(),
                title: t.title.clone(),
                detail: thing,
                open: format!("task/{}", t.id),
            });
        }
    }
    // Jobs done: the notes typed after Done (part numbers, where bought).
    for t in &tasks {
        for c in store.effective_completions(t.id)? {
            let Some(n) = normal(&c.notes) else { continue };
            if matches(&w, &[n, &t.title]) {
                hits.push(Hit {
                    kind: HitKind::Job,
                    id: c.id.to_string(),
                    title: t.title.clone(),
                    detail: format!("Done {}: {}", c.at.strftime("%b %-d, %Y"), n),
                    open: format!("task/{}", t.id),
                });
            }
        }
    }
    if !limited {
        for k in store.list::<Contractor>()? {
            let company = k.company.clone().unwrap_or_default();
            let phone = k.phone.clone().unwrap_or_default();
            let email = k.email.clone().unwrap_or_default();
            let trades = k.trades.join(", ");
            if matches(&w, &[&k.name, &company, &trades, &phone, &email]) {
                hits.push(Hit {
                    kind: HitKind::Contractor,
                    id: k.id.to_string(),
                    title: if company.is_empty() {
                        k.name.clone()
                    } else {
                        company.clone()
                    },
                    detail: trades,
                    open: format!("contractor/{}", k.id),
                });
            }
        }
        for f in store.list::<Fact>()? {
            if !here(f.property) {
                continue;
            }
            let value = if f.sensitivity == Sensitivity::Sensitive {
                ""
            } else {
                f.value.as_str()
            };
            if matches(&w, &[&f.label, value]) {
                hits.push(Hit {
                    kind: HitKind::Fact,
                    id: f.id.to_string(),
                    title: f.label.clone(),
                    detail: value.to_string(),
                    open: "home".into(),
                });
            }
        }
        for n in store.list::<Note>()? {
            if n.text.sensitivity == Sensitivity::Sensitive {
                continue;
            }
            let (open, title) = match n.about.kind {
                EntityKind::Item => match items.iter().find(|i| i.id.to_string() == n.about.id) {
                    Some(i) => (format!("thing/{}", i.id), i.name.clone()),
                    None => continue,
                },
                EntityKind::Property if property.is_none_or(|p| p.to_string() == n.about.id) => {
                    ("home".to_string(), "Note about the house".to_string())
                }
                _ => continue,
            };
            if matches(&w, &[&n.text.value]) {
                hits.push(Hit {
                    kind: HitKind::Note,
                    id: n.id.to_string(),
                    title,
                    detail: n.text.value.chars().take(140).collect(),
                    open,
                });
            }
        }
    }
    hits.truncate(MAX_HITS);
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_appear_in_any_order_and_case() {
        let w = words("pump WELL");
        assert!(matches(&w, &["Well pump", "Goulds"]));
        assert!(!matches(&w, &["Sump pump"]));
        assert!(!matches(&words(""), &["anything"]));
    }
}
