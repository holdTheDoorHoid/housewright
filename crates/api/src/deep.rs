//! "Get to know your home" (D-369): the deeper questionnaire's commands.
//!
//! `deep_questions` lists the sections and questions that apply to the
//! home in view, each with what is already recorded. `deep_answer` saves
//! one answer through the existing record commands (a home fact, a quirk
//! note, a contractor), so every answer lands where the binder already
//! prints it and syncs like any other record. Nothing is stored for the
//! questionnaire itself; a skipped question is simply unanswered.
//!
//! Who may answer: owners and members (as for Home details' answers,
//! D-368). Limited members see the questions read-only; the command
//! refuses them.

use std::collections::BTreeSet;

use housewright_core::deep::{self, Kind, Question, Traits};
use housewright_core::ids::*;
use housewright_core::landlord::clean_text;
use housewright_core::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::binder::AddNoteArgs;
use crate::contractors::ContractorIn;
use crate::*;

pub(crate) const DEEP_COMMANDS: &[&str] = &["deep_questions", "deep_answer"];

/// Longest answer accepted; a sentence or two is what is asked for.
const ANSWER_MAX: usize = 2000;
/// Longest account number, phone number and "what for" accepted.
const ACCOUNT_MAX: usize = 80;
const PHONE_MAX: usize = 40;
const NOTES_MAX: usize = 500;

/// Trims and cleans one typed field (bidi and invisible characters out, as
/// on Home details), refusing it when it is too long rather than cutting it.
fn field(s: Option<&str>, max: usize, what: &str) -> Result<Option<String>, ApiError> {
    let Some(s) = s else { return Ok(None) };
    if s.chars().count() > max {
        return Err(ApiError::invalid(format!("{what} is too long")));
    }
    Ok(Some(clean_text(s, max, false).trim().to_string()))
}

#[derive(Serialize)]
pub struct DeepOut {
    pub property_name: String,
    /// Owners and members may answer; limited members only look.
    pub can_edit: bool,
    pub answered: usize,
    pub total: usize,
    pub sections: Vec<DeepSectionOut>,
    /// For "which room?" on paint colours and quirks.
    pub rooms: Vec<RoomDto>,
    /// For "which thing?" on quirks.
    pub things: Vec<RoomDto>,
}

#[derive(Serialize)]
pub struct DeepSectionOut {
    pub key: String,
    pub title: String,
    pub intro: String,
    pub answered: usize,
    pub total: usize,
    pub questions: Vec<DeepQuestionOut>,
}

#[derive(Serialize)]
pub struct DeepQuestionOut {
    #[serde(flatten)]
    pub q: Question,
    /// Answers are kept for the sealed volume whatever "Private" says
    /// (a hidden key, the alarm code, the Wi-Fi password).
    pub always_sealed: bool,
    /// What "Private" starts as for a new answer: what the core applies
    /// when the person leaves it alone.
    pub private_default: bool,
    pub answered: bool,
    /// Fact and account questions: the saved fact (its value hidden when
    /// sensitive, as on the facts sheet).
    pub fact: Option<FactOut>,
    /// Account questions: the account-number fact, always sensitive.
    pub account: Option<FactOut>,
    /// Facts questions: every answer, room by room.
    pub facts: Vec<FactOut>,
    /// Quirk questions: every answer.
    pub notes: Vec<DeepNoteOut>,
    /// Contact questions: the contractors that answer it.
    pub contacts: Vec<DeepContactOut>,
}

#[derive(Serialize)]
pub struct DeepNoteOut {
    pub id: String,
    /// The answer without the question's lead-in; `None` when private and
    /// the viewer may not see it.
    pub text: Option<String>,
    pub sensitive: bool,
    /// "the house", a room's or a thing's name.
    pub about: String,
}

#[derive(Serialize)]
pub struct DeepContactOut {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
}

#[derive(Deserialize)]
pub struct DeepAnswerArgs {
    pub key: String,
    /// The answer: the fact's value, the quirk's text, the provider's name
    /// or the contact's name. Absent on a fact edit keeps a hidden value.
    #[serde(default)]
    pub value: Option<String>,
    /// Account questions: the account number (always sealed). Absent or
    /// empty leaves it as it is.
    #[serde(default)]
    pub account: Option<String>,
    /// The person's "Private" tick; absent uses the question's default.
    #[serde(default)]
    pub sensitive: Option<bool>,
    /// Facts questions: the room; quirk questions: see `about_kind`.
    #[serde(default)]
    pub room_id: Option<String>,
    /// Facts questions: the answer being changed; absent adds one.
    #[serde(default)]
    pub fact_id: Option<String>,
    /// Quirks: `property` (default), `room` or `item`.
    #[serde(default)]
    pub about_kind: Option<String>,
    #[serde(default)]
    pub about_id: Option<String>,
    /// Contacts: phone number and what they are for.
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

impl Api {
    pub(crate) fn deep_call(&mut self, cmd: &str, a: Value) -> Option<Result<Value, ApiError>> {
        match cmd {
            "deep_questions" => Some(self.deep_questions().and_then(ok)),
            "deep_answer" => Some(args(a).and_then(|a: DeepAnswerArgs| {
                self.deep_answer(a)?;
                ok(self.deep_questions()?)
            })),
            _ => None,
        }
    }

    fn deep_questions(&self) -> Result<DeepOut, ApiError> {
        let p = self.focus_property()?;
        let me = self.me()?;
        let see = me.role.can_see_sensitive();
        let items: Vec<Item> = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| i.property == p.id)
            .collect();
        let facts: Vec<Fact> = self
            .store
            .list::<Fact>()?
            .into_iter()
            .filter(|f| f.property == p.id)
            .collect();
        let rooms: Vec<Room> = self.store.list_by::<Room>("property", &p.id.to_string())?;
        let contractors: Vec<Contractor> = self.store.list()?;
        let profile = self.store.profile(p.id)?;
        let traits = Traits::of(profile.as_ref(), &items);

        // Notes about this home, its rooms and its things.
        let pid = p.id.to_string();
        let room_ids: BTreeSet<String> = rooms.iter().map(|r| r.id.to_string()).collect();
        let item_ids: BTreeSet<String> = items.iter().map(|i| i.id.to_string()).collect();
        let mut notes: Vec<Note> = self
            .store
            .list::<Note>()?
            .into_iter()
            .filter(|n| match n.about.kind {
                EntityKind::Property => n.about.id == pid,
                EntityKind::Room => room_ids.contains(&n.about.id),
                EntityKind::Item => item_ids.contains(&n.about.id),
                _ => false,
            })
            .collect();
        notes.sort_by_key(|n| (n.at, n.id));
        let about = |n: &Note| -> String {
            match n.about.kind {
                EntityKind::Room => rooms
                    .iter()
                    .find(|r| r.id.to_string() == n.about.id)
                    .map(|r| r.name.clone()),
                EntityKind::Item => items
                    .iter()
                    .find(|i| i.id.to_string() == n.about.id)
                    .map(|i| i.name.clone()),
                _ => None,
            }
            .unwrap_or_else(|| "The house".to_string())
        };

        let mut sections = Vec::new();
        let (mut answered_all, mut total_all) = (0, 0);
        let applicable = deep::questions(&traits);
        for (key, title, intro) in deep::SECTIONS {
            let mut qs = Vec::new();
            for q in applicable.iter().filter(|q| q.section == *key) {
                let mut out = DeepQuestionOut {
                    q: (*q).clone(),
                    always_sealed: deep::always_sealed(q),
                    private_default: match q.kind {
                        Kind::Fact | Kind::Facts => {
                            deep::fact_sensitivity(q) == Sensitivity::Sensitive
                        }
                        Kind::Quirk => q.sensitive,
                        Kind::Account | Kind::Contact => false,
                    },
                    answered: false,
                    fact: None,
                    account: None,
                    facts: Vec::new(),
                    notes: Vec::new(),
                    contacts: Vec::new(),
                };
                match q.kind {
                    Kind::Fact | Kind::Account => {
                        if let Some(f) = facts.iter().find(|f| deep::fact_answers(q, f)) {
                            out.fact = Some(self.fact_out(f)?);
                        }
                        if q.kind == Kind::Account {
                            let k = deep::account_key(q.key);
                            if let Some(f) = facts.iter().find(|f| f.key.as_deref() == Some(&k)) {
                                out.account = Some(self.fact_out(f)?);
                            }
                        }
                        out.answered = out.fact.is_some();
                    }
                    Kind::Facts => {
                        for f in facts.iter().filter(|f| deep::fact_answers(q, f)) {
                            out.facts.push(self.fact_out(f)?);
                        }
                        out.answered = !out.facts.is_empty();
                    }
                    Kind::Quirk => {
                        for n in notes
                            .iter()
                            .filter(|n| deep::is_quirk_answer(q, &n.text.value))
                        {
                            let sensitive = n.text.sensitivity == Sensitivity::Sensitive;
                            let text = n.text.value[q.label.len() + 1..].trim().to_string();
                            out.notes.push(DeepNoteOut {
                                id: n.id.to_string(),
                                text: (!sensitive || see).then_some(text),
                                sensitive,
                                about: about(n),
                            });
                        }
                        out.answered = !out.notes.is_empty();
                    }
                    Kind::Contact => {
                        for k in contractors.iter().filter(|k| {
                            k.trades.iter().any(|t| {
                                let t = t.to_lowercase();
                                t == q.label.to_lowercase()
                                    || q.matches.iter().any(|m| t.contains(m))
                            })
                        }) {
                            out.contacts.push(DeepContactOut {
                                id: k.id.to_string(),
                                name: k.name.clone(),
                                phone: k.phone.clone(),
                            });
                        }
                        out.answered = !out.contacts.is_empty();
                    }
                }
                qs.push(out);
            }
            if qs.is_empty() {
                continue;
            }
            let answered = qs.iter().filter(|q| q.answered).count();
            answered_all += answered;
            total_all += qs.len();
            sections.push(DeepSectionOut {
                key: key.to_string(),
                title: title.to_string(),
                intro: intro.to_string(),
                answered,
                total: qs.len(),
                questions: qs,
            });
        }
        let mut room_list: Vec<RoomDto> = rooms
            .iter()
            .map(|r| RoomDto {
                id: r.id.to_string(),
                name: r.name.clone(),
            })
            .collect();
        room_list.sort_by_key(|r| r.name.to_lowercase());
        let mut things: Vec<RoomDto> = items
            .iter()
            .map(|i| RoomDto {
                id: i.id.to_string(),
                name: i.name.clone(),
            })
            .collect();
        things.sort_by_key(|r| r.name.to_lowercase());
        Ok(DeepOut {
            property_name: p.name,
            can_edit: me.role.can_edit_plan(),
            answered: answered_all,
            total: total_all,
            sections,
            rooms: room_list,
            things,
        })
    }

    fn deep_answer(&mut self, a: DeepAnswerArgs) -> Result<(), ApiError> {
        // The same people who may change the home's answers (D-368).
        self.need_writer()?;
        let q = deep::find(&a.key)
            .ok_or_else(|| ApiError::invalid(format!("no question '{}'", a.key)))?;
        let p = self.focus_property()?;
        // Quirks and room-by-room answers may run to a few lines.
        let value = match a.value.as_deref() {
            Some(v) if v.chars().count() > ANSWER_MAX => {
                return Err(ApiError::invalid("that answer is too long".to_string()));
            }
            Some(v) => Some(clean_text(v, ANSWER_MAX, true).trim().to_string()),
            None => None,
        };
        let account = field(a.account.as_deref(), ACCOUNT_MAX, "that account number")?;
        let phone = field(a.phone.as_deref(), PHONE_MAX, "that phone number")?;
        let notes = field(a.notes.as_deref(), NOTES_MAX, "\"what for\"")?;
        let always = deep::always_sealed(q);
        let facts: Vec<Fact> = self
            .store
            .list::<Fact>()?
            .into_iter()
            .filter(|f| f.property == p.id)
            .collect();
        // The sealed-volume setting a fact answer is saved with. Secrets are
        // always sealed (an un-ticked box is ignored); otherwise un-ticking
        // is honoured only when the words do not sound private, so "safe
        // combination 12-34" is never printed in the main volume.
        let sensitive_for = |existing: Option<&Fact>, value: Option<&str>| -> Option<bool> {
            let words = value
                .filter(|v| !v.is_empty())
                .or(existing.map(|f| f.value.as_str()))
                .is_some_and(deep::sounds_private);
            if always || a.sensitive == Some(true) || words {
                return Some(true);
            }
            match (a.sensitive, existing) {
                (Some(s), _) => Some(s),
                // An existing answer keeps its own setting.
                (None, Some(_)) => None,
                (None, None) => Some(deep::fact_sensitivity(q) == Sensitivity::Sensitive),
            }
        };
        match q.kind {
            Kind::Fact | Kind::Account => {
                let existing = facts.iter().find(|f| deep::fact_answers(q, f));
                let has_value = value.as_deref().is_some_and(|v| !v.is_empty());
                if has_value || (existing.is_some() && a.sensitive.is_some()) {
                    self.save_fact(SaveFactArgs {
                        id: existing.map(|f| f.id.to_string()),
                        group: existing
                            .map(|f| f.category.clone())
                            .unwrap_or_else(|| q.group.to_string()),
                        label: existing
                            .map(|f| f.label.clone())
                            .unwrap_or_else(|| q.label.to_string()),
                        value: value.clone().filter(|v| !v.is_empty()),
                        sensitive: sensitive_for(existing, value.as_deref()),
                        key: Some(q.key.to_string()),
                        room_id: existing.and_then(|f| f.room.map(|r| r.to_string())),
                        pin_id: None,
                    })?;
                } else if existing.is_none() && q.kind == Kind::Fact {
                    return Err(ApiError::invalid("write the answer".to_string()));
                }
                if q.kind == Kind::Account
                    && let Some(n) = account.as_deref().filter(|n| !n.is_empty())
                {
                    let k = deep::account_key(q.key);
                    let existing = facts.iter().find(|f| f.key.as_deref() == Some(&k));
                    self.save_fact(SaveFactArgs {
                        id: existing.map(|f| f.id.to_string()),
                        group: "utilities".to_string(),
                        label: existing
                            .map(|f| f.label.clone())
                            .unwrap_or_else(|| deep::account_label(q.label)),
                        value: Some(n.to_string()),
                        // Account numbers are always for the sealed volume.
                        sensitive: Some(true),
                        key: Some(k),
                        room_id: None,
                        pin_id: None,
                    })?;
                }
                Ok(())
            }
            Kind::Facts => {
                let existing = match a.fact_id.as_deref().filter(|s| !s.is_empty()) {
                    Some(id) => {
                        let id: FactId = parse_id(id, "fact")?;
                        let f = facts
                            .iter()
                            .find(|f| f.id == id && deep::fact_answers(q, f))
                            .ok_or_else(|| {
                                ApiError::invalid("that answer is not part of this question")
                            })?;
                        Some(f)
                    }
                    None => None,
                };
                let room = a.room_id.clone().filter(|r| !r.is_empty());
                let room_name = match &room {
                    Some(r) => {
                        let r: Room = self
                            .store
                            .fetch(&parse_id::<RoomId>(r, "room")?.to_string())?;
                        if r.property != p.id {
                            return Err(ApiError::invalid("that room is in another home"));
                        }
                        Some(r.name)
                    }
                    None => None,
                };
                let label = match &room_name {
                    Some(r) => format!("{}: {r}", q.label),
                    None => q.label.to_string(),
                };
                if existing.is_none() && value.as_deref().unwrap_or("").is_empty() {
                    return Err(ApiError::invalid("write the answer".to_string()));
                }
                let sensitive = sensitive_for(existing, value.as_deref());
                self.save_fact(SaveFactArgs {
                    id: existing.map(|f| f.id.to_string()),
                    group: q.group.to_string(),
                    label,
                    value: value.filter(|v| !v.is_empty()),
                    sensitive,
                    key: Some(q.key.to_string()),
                    room_id: Some(room.unwrap_or_default()),
                    pin_id: None,
                })?;
                Ok(())
            }
            Kind::Quirk => {
                let text = value.unwrap_or_default();
                if text.is_empty() {
                    return Err(ApiError::invalid("write the answer".to_string()));
                }
                let (about_kind, about_id) = match (a.about_kind.as_deref(), a.about_id) {
                    (Some(k @ ("room" | "item")), Some(id)) if !id.is_empty() => {
                        (k.to_string(), id)
                    }
                    _ => ("property".to_string(), p.id.to_string()),
                };
                // The thing or room must be in this home.
                match about_kind.as_str() {
                    "room" => {
                        let r: Room = self
                            .store
                            .fetch(&parse_id::<RoomId>(&about_id, "room")?.to_string())?;
                        if r.property != p.id {
                            return Err(ApiError::invalid("that room is in another home"));
                        }
                    }
                    "item" => {
                        let i: Item = self
                            .store
                            .fetch(&parse_id::<ItemId>(&about_id, "item")?.to_string())?;
                        if i.property != p.id {
                            return Err(ApiError::invalid("that thing is in another home"));
                        }
                    }
                    _ => {}
                }
                self.add_note(AddNoteArgs {
                    about_kind,
                    about_id,
                    // A secret question, a tick, or words that sound private
                    // (a hiding place, a code) seal it; un-ticking cannot
                    // print any of those in the main volume.
                    sensitive: Some(
                        always || a.sensitive == Some(true) || deep::sounds_private(&text),
                    ),
                    text: deep::quirk_text(q, &text),
                })?;
                Ok(())
            }
            Kind::Contact => {
                let name = value.unwrap_or_default();
                if name.is_empty() {
                    return Err(ApiError::invalid("write their name".to_string()));
                }
                self.save_contractor(ContractorIn {
                    id: None,
                    name,
                    trades: vec![q.label.to_string()],
                    phone: phone.filter(|p| !p.is_empty()),
                    email: None,
                    notes_private: a.sensitive == Some(true)
                        || notes.as_deref().is_some_and(deep::sounds_private),
                    notes: notes.filter(|n| !n.is_empty()),
                    emergency: q.emergency,
                    company: None,
                    website: None,
                    service_area: None,
                    licence_number: None,
                    licence_expires: None,
                    insurance_number: None,
                    insurance_expires: None,
                    private_rating: None,
                    would_hire_again: None,
                    private_notes: None,
                })?;
                Ok(())
            }
        }
    }
}
