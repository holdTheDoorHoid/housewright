//! The audit view: a readable projection of the operation log
//! ("Alex marked 'Replace furnace filter' done on 2026-11-27").
//!
//! Values are never printed, only which fields changed, so sensitive values
//! (D-41) cannot leak into the audit view.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;
use serde_json::Value;

use crate::error::Result;
use crate::ids::MemberId;
use crate::model::{EntityKind, Member, MemberKind};
use crate::oplog::{DELETED_FIELD, Op, RECORD_FIELD};
use crate::schedule::civil_date;
use crate::store::Store;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AuditEntry {
    pub at: Timestamp,
    pub author: MemberId,
    pub text: String,
}

/// What a person calls each kind of record. Never the internal name
/// (`suggestion_answer`): History is read by people, not developers.
fn noun(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Item => "thing",
        EntityKind::MeterReading => "meter reading",
        EntityKind::CompletionDetail => "completion details",
        EntityKind::TemplateFields => "own fields of template",
        EntityKind::Profile => "home questions",
        EntityKind::SuggestionAnswer => "answer to a suggestion",
        EntityKind::BinderPrint => "binder print",
        EntityKind::Wall => "wall",
        EntityKind::Opening => "door or window on the floor plan",
        EntityKind::PlanPin => "pin on the floor plan",
        EntityKind::PlanLabel => "label on the floor plan",
        EntityKind::RecallDismissal => "recall",
        EntityKind::ContractorRating => "contractor rating",
        EntityKind::ContractorNote => "contractor note",
        EntityKind::Supply => "tool or supply",
        EntityKind::ShareLink => "shared link",
        EntityKind::LinkReport => "report from a link",
        EntityKind::LinkReply => "reply to a report",
        EntityKind::Fact => "home fact",
        EntityKind::NotifyChannel => "app for reminders",
        k => k.as_str(),
    }
}

/// "a thing", "an answer to a suggestion".
fn a_noun(kind: EntityKind) -> String {
    let n = noun(kind).replace('_', " ");
    let article = if n.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {n}")
}

/// The audit trail, oldest first. Consecutive ops by the same author on the
/// same entity (one save) are one entry. Dates are shown in `tz`.
pub fn audit_log(store: &Store, tz: &TimeZone) -> Result<Vec<AuditEntry>> {
    let ops = store.ops()?;
    let mut seen: BTreeSet<(EntityKind, String)> = BTreeSet::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < ops.len() {
        let first = &ops[i];
        let mut j = i + 1;
        while j < ops.len()
            && ops[j].author == first.author
            && ops[j].kind == first.kind
            && ops[j].entity == first.entity
            && !ops[j].field.starts_with('$')
            && !first.field.starts_with('$')
        {
            j += 1;
        }
        let group = &ops[i..j];
        let created = seen.insert((first.kind, first.entity.clone()));
        let text = describe(store, group, created, tz);
        out.push(AuditEntry {
            at: Timestamp::from_millisecond(first.hlc.wall_ms as i64).unwrap_or_default(),
            author: first.author,
            text,
        });
        i = j;
    }
    Ok(out)
}

fn label(store: &Store, kind: EntityKind, id: &str) -> String {
    let data = match store.raw(kind, id) {
        Ok(Some(r)) => r.data,
        _ => return a_noun(kind),
    };
    for key in ["title", "name", "label"] {
        if let Some(Value::String(s)) = data.get(key) {
            return format!("{} '{s}'", noun(kind));
        }
    }
    a_noun(kind)
}

/// The title of a task, contractor or thing a record points at, if known.
fn title_of(store: &Store, kind: EntityKind, id: Option<&Value>) -> Option<String> {
    let id = id.and_then(Value::as_str)?;
    let data = store.raw(kind, id).ok().flatten()?.data;
    ["title", "name"]
        .iter()
        .find_map(|k| data.get(*k).and_then(Value::as_str))
        .map(|t| format!("'{t}'"))
}

/// Camera file names ("1000000019.jpg", "IMG_2041.HEIC", "PXL_2026...")
/// say nothing to a reader.
fn generic_file_name(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let lower = stem.to_ascii_lowercase();
    let prefixed = [
        "img_",
        "img-",
        "pxl_",
        "dsc_",
        "dsc",
        "photo_",
        "image_",
        "image",
        "screenshot_",
    ]
    .iter()
    .find_map(|p| lower.strip_prefix(p));
    let rest = prefixed.unwrap_or(&lower);
    (prefixed.is_some() || !rest.is_empty())
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || "_-. ".contains(c))
}

fn title_of_task(store: &Store, task: Option<&Value>) -> String {
    let Some(Value::String(id)) = task else {
        return "a task".into();
    };
    match store.raw(EntityKind::Task, id) {
        Ok(Some(r)) => match r.data.get("title") {
            Some(Value::String(t)) => format!("'{t}'"),
            _ => "a task".into(),
        },
        _ => "a task".into(),
    }
}

fn date_of(v: Option<&Value>, tz: &TimeZone) -> String {
    v.and_then(Value::as_str)
        .and_then(|s| s.parse::<Timestamp>().ok())
        .map(|t| civil_date(t, tz).to_string())
        .unwrap_or_else(|| "an unknown date".into())
}

/// Entries written by the Home Assistant bridge (D-117) say so, and name
/// the person when the bridge marked something done for them:
/// "Ana marked 'Replace the filter' done on 2026-11-28, via Home Assistant";
/// "Recorded a reading of 45 on meter 'Loads washed', via Home Assistant".
fn describe(store: &Store, group: &[Op], created: bool, tz: &TimeZone) -> String {
    let first = &group[0];
    let via_ha = store
        .get::<Member>(&first.author.to_string())
        .ok()
        .flatten()
        .is_some_and(|m| m.kind == MemberKind::HomeAssistant);
    if !via_ha {
        return describe_as(store, group, created, tz, &store.member_name(first.author));
    }
    let done_by = (first.field == RECORD_FIELD && first.kind == EntityKind::Completion)
        .then(|| first.value.get("done_by").and_then(Value::as_str))
        .flatten()
        .and_then(|m| m.parse::<MemberId>().ok());
    let text = match done_by {
        Some(m) => describe_as(store, group, created, tz, &store.member_name(m)),
        None => {
            // Without a person: drop the subject ("Recorded a reading ...").
            let t = describe_as(store, group, created, tz, "");
            let t = t.trim_start();
            let mut c = t.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        }
    };
    format!("{text}, via Home Assistant")
}

fn describe_as(store: &Store, group: &[Op], created: bool, tz: &TimeZone, who: &str) -> String {
    let first = &group[0];
    let kind = first.kind;
    match first.field.as_str() {
        DELETED_FIELD => format!("{who} deleted {}", label(store, kind, &first.entity)),
        RECORD_FIELD => {
            let r = &first.value;
            match kind {
                EntityKind::Completion => {
                    let task = title_of_task(store, r.get("task"));
                    if r.get("voids").is_some_and(|v| !v.is_null()) {
                        format!("{who} cancelled a completion of {task} logged by mistake")
                    } else {
                        format!("{who} marked {task} done on {}", date_of(r.get("at"), tz))
                    }
                }
                EntityKind::Snooze => format!(
                    "{who} snoozed {} until {}",
                    title_of_task(store, r.get("task")),
                    r.get("until").and_then(Value::as_str).unwrap_or("?")
                ),
                EntityKind::MeterReading => {
                    let meter = r
                        .get("meter")
                        .and_then(Value::as_str)
                        .map(|m| label(store, EntityKind::Meter, m))
                        .unwrap_or_else(|| "a meter".into());
                    let value = r.get("value").and_then(Value::as_f64).unwrap_or(f64::NAN);
                    format!("{who} recorded a reading of {value} on {meter}")
                }
                EntityKind::Attachment => {
                    // "attached 'manual.pdf' to thing 'Furnace'"; a camera
                    // file name becomes "a photo".
                    let name = r.get("name").and_then(Value::as_str).unwrap_or("");
                    let what = if name.is_empty() || generic_file_name(name) {
                        match r.get("kind").and_then(Value::as_str) {
                            Some("manual") => "a manual".to_string(),
                            Some("receipt") => "a receipt".to_string(),
                            Some("warranty") => "a warranty".to_string(),
                            Some("photo") => "a photo".to_string(),
                            _ if r
                                .get("media_type")
                                .and_then(Value::as_str)
                                .is_some_and(|m| m.starts_with("image/")) =>
                            {
                                "a photo".to_string()
                            }
                            _ => "a file".to_string(),
                        }
                    } else {
                        format!("'{name}'")
                    };
                    let to = r
                        .get("about")
                        .and_then(|a| {
                            let kind: EntityKind =
                                serde_json::from_value(a.get("kind")?.clone()).ok()?;
                            let id = a.get("id")?.as_str()?;
                            Some(label(store, kind, id))
                        })
                        .map(|l| format!(" to {l}"))
                        .unwrap_or_default();
                    format!("{who} attached {what}{to}")
                }
                EntityKind::SuggestionAnswer => {
                    // The key is `task:<id>` or `ask:<slug>`.
                    let key = r.get("key").and_then(Value::as_str).unwrap_or("");
                    let about = key
                        .strip_prefix("task:")
                        .map(|id| title_of_task(store, Some(&Value::String(id.into()))))
                        .unwrap_or_else(|| "this week's suggestion".into());
                    match r.get("answer").and_then(Value::as_str) {
                        Some("added") => format!("{who} said yes to {about}"),
                        Some("not_for_us") => format!("{who} said {about} is not for this home"),
                        Some("later") => format!("{who} put off {about} for a few weeks"),
                        _ => format!("{who} answered {about}"),
                    }
                }
                EntityKind::BinderPrint => format!("{who} printed the house binder"),
                EntityKind::RecallDismissal => format!("{who} marked a recall \"not mine\""),
                EntityKind::ContractorRating => format!(
                    "{who} rated {}",
                    title_of(store, EntityKind::Contractor, r.get("contractor"))
                        .map(|t| format!("contractor {t}"))
                        .unwrap_or_else(|| "a contractor".into())
                ),
                EntityKind::ContractorNote => format!(
                    "{who} added a note about {}",
                    title_of(store, EntityKind::Contractor, r.get("contractor"))
                        .map(|t| format!("contractor {t}"))
                        .unwrap_or_else(|| "a contractor".into())
                ),
                EntityKind::Note => format!("{who} added a note"),
                // Costs and readings are values: never shown here (D-58).
                EntityKind::CompletionDetail => {
                    let task = r
                        .get("completion")
                        .and_then(Value::as_str)
                        .and_then(|c| store.raw(EntityKind::Completion, c).ok().flatten())
                        .map(|c| title_of_task(store, c.data.get("task")))
                        .unwrap_or_else(|| "a task".into());
                    format!("{who} added details to a completion of {task}")
                }
                _ => format!("{who} added {}", label(store, kind, &first.entity)),
            }
        }
        _ => {
            let what = label(store, kind, &first.entity);
            if created {
                format!("{who} added {what}")
            } else {
                if kind == EntityKind::Task && group.len() == 1 && first.field == "active" {
                    let state = if first.value == Value::Bool(true) {
                        "on"
                    } else {
                        "off"
                    };
                    return format!("{who} switched {state} {what}");
                }
                let fields: Vec<String> = group.iter().map(|o| o.field.replace('_', " ")).collect();
                format!("{who} changed the {} of {what}", fields.join(", "))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_file_names_are_generic() {
        for n in [
            "1000000019.jpg",
            "IMG_2041.HEIC",
            "PXL_20261128_141502.jpg",
            "image.png",
            "DSC01234.JPG",
        ] {
            assert!(generic_file_name(n), "{n}");
        }
        for n in [
            "furnace manual.pdf",
            "receipt-home-depot.pdf",
            "IMG_kitchen.jpg",
        ] {
            assert!(!generic_file_name(n), "{n}");
        }
    }

    #[test]
    fn nouns_read_as_words() {
        for k in &EntityKind::ALL {
            let n = noun(*k);
            assert!(!n.contains('_'), "{k:?} reads as {n}");
        }
        assert_eq!(
            a_noun(EntityKind::SuggestionAnswer),
            "an answer to a suggestion"
        );
        assert_eq!(a_noun(EntityKind::Item), "a thing");
    }
}
