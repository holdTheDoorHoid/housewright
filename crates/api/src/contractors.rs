//! Phase 9 commands: contractors (D-28): contacts and trades, licence and
//! insurance, the household's private opinion, and the jobs they did.
//!
//! The household's opinion (each person's rating and "would hire again",
//! and dated household notes, D-155) is shown to the owner and members,
//! to limited members only when an owner allows it, and never leaves the
//! household's own screens: the binder drops it, the Home Assistant bridge
//! never reads contractors, and no server extra gets it (D-16).
//!
//! Each contractor also gets one-tap searches on Google Maps, Yelp and the
//! BBB (D-156): links built here from the name and service area, opened
//! outside the app; nothing is fetched or stored.

use std::collections::BTreeMap;

use housewright_core::contractors;
use housewright_core::ids::*;
use housewright_core::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// A licence or insurance certificate within this many days of lapsing
/// shows as "ending soon".
const CREDENTIAL_SOON_DAYS: i64 = 30;

#[derive(Deserialize)]
pub struct SettingsArgs {
    pub limited_see_opinions: bool,
}

/// A contractor as saved. Fields marked "absent = unchanged" can be left
/// out by screens that do not show them (the binder's "Who to call").
#[derive(Deserialize)]
pub struct ContractorIn {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub trades: Vec<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Notes go in the sealed volume only.
    #[serde(default)]
    pub notes_private: bool,
    #[serde(default)]
    pub emergency: bool,
    // Absent = unchanged; "" clears.
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub service_area: Option<String>,
    #[serde(default)]
    pub licence_number: Option<String>,
    #[serde(default)]
    pub licence_expires: Option<String>,
    #[serde(default)]
    pub insurance_number: Option<String>,
    #[serde(default)]
    pub insurance_expires: Option<String>,
    /// 1 to 5; 0 clears. Absent = unchanged.
    #[serde(default)]
    pub private_rating: Option<u8>,
    /// "yes", "no" or "" (not said). Absent = unchanged.
    #[serde(default)]
    pub would_hire_again: Option<String>,
    #[serde(default)]
    pub private_notes: Option<String>,
}

#[derive(Serialize)]
pub struct CredentialOut {
    /// `None` when marked sensitive and the viewer may not see it.
    pub number: Option<String>,
    pub expires: Option<Date>,
    /// `ok`, `ending_soon`, `ended` or `no_date`.
    pub state: &'static str,
}

/// One person's rating.
#[derive(Serialize)]
pub struct RatingOut {
    /// Absent for a rating saved before ratings were per person.
    pub member_id: Option<String>,
    pub name: String,
    pub rating: Option<u8>,
    pub would_hire_again: Option<bool>,
    pub at: Option<jiff::Timestamp>,
    pub mine: bool,
}

/// A household note about a contractor.
#[derive(Serialize)]
pub struct NoteOut {
    /// Absent for a note saved before notes had authors.
    pub id: Option<String>,
    pub by: Option<String>,
    pub at: Option<jiff::Timestamp>,
    pub text: String,
    /// The viewer may remove it (its author, or an owner).
    pub can_remove: bool,
}

/// The household's own opinion (D-155). Never printed or shared.
#[derive(Serialize)]
pub struct PrivateOut {
    /// The household score: the average of everyone's 1 to 5.
    pub average: Option<f64>,
    pub count: usize,
    pub yes: usize,
    pub no: usize,
    pub would_hire_again: bool,
    /// The viewer's own rating.
    pub rating: Option<u8>,
    pub my_would_hire_again: Option<bool>,
    pub ratings: Vec<RatingOut>,
    pub notes: Vec<NoteOut>,
    /// The viewer may rate and add notes (not limited members).
    pub can_rate: bool,
}

/// A search for the contractor on a review site, opened outside the app.
#[derive(Serialize)]
pub struct LookUpOut {
    pub site: &'static str,
    pub label: &'static str,
    pub url: String,
}

#[derive(Serialize)]
pub struct ContractorSettingsOut {
    pub limited_see_opinions: bool,
    pub can_change: bool,
}

#[derive(Deserialize)]
pub struct RateArgs {
    pub id: String,
    /// 1 to 5; 0 clears.
    #[serde(default)]
    pub rating: Option<u8>,
    /// "yes", "no" or "" (not said).
    #[serde(default)]
    pub would_hire_again: Option<String>,
}

#[derive(Deserialize)]
pub struct NoteArgs {
    pub id: String,
    pub text: String,
}

/// Percent-encode a search term for a query string.
fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Searches for a contractor on Google Maps, Yelp and the BBB (D-156),
/// from the business (or person's) name and the area they work in.
pub fn look_up(c: &Contractor) -> Vec<LookUpOut> {
    let who = c
        .company
        .as_deref()
        .filter(|x| !x.trim().is_empty())
        .unwrap_or(&c.name)
        .trim()
        .to_string();
    let place = c
        .service_area
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let both = match place {
        Some(p) => format!("{who} {p}"),
        None => who.clone(),
    };
    let loc = |key: &str| {
        place
            .map(|p| format!("&{key}={}", enc(p)))
            .unwrap_or_default()
    };
    vec![
        LookUpOut {
            site: "google_maps",
            label: "Google Maps",
            url: format!(
                "https://www.google.com/maps/search/?api=1&query={}",
                enc(&both)
            ),
        },
        LookUpOut {
            site: "yelp",
            label: "Yelp",
            url: format!(
                "https://www.yelp.com/search?find_desc={}{}",
                enc(&who),
                loc("find_loc")
            ),
        },
        LookUpOut {
            site: "bbb",
            label: "BBB",
            url: format!(
                "https://www.bbb.org/search?find_text={}{}",
                enc(&who),
                loc("find_loc")
            ),
        },
    ]
}

#[derive(Serialize)]
pub struct ContractorOut {
    pub id: String,
    pub name: String,
    pub company: Option<String>,
    pub trades: Vec<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    pub service_area: Option<String>,
    pub notes: Option<String>,
    pub notes_private: bool,
    pub emergency: bool,
    pub licence: Option<CredentialOut>,
    pub insurance: Option<CredentialOut>,
    /// Absent for limited members (unless an owner allows it).
    pub private: Option<PrivateOut>,
    /// Searches on review sites (opened outside the app).
    pub look_up: Vec<LookUpOut>,
    pub jobs: usize,
    /// What they were paid, in the household's currency (minor units).
    pub spent: i64,
}

#[derive(Serialize)]
pub struct JobOut {
    pub completion_id: String,
    pub task_id: String,
    pub task_title: String,
    pub at: jiff::Timestamp,
    pub item_id: Option<String>,
    pub item_name: Option<String>,
    pub room_name: Option<String>,
    pub costs: Vec<CostLineOut>,
    pub total: i64,
}

#[derive(Serialize)]
pub struct ContractorPage {
    pub contractor: ContractorOut,
    pub jobs: Vec<JobOut>,
    pub currency: String,
    /// The insurance certificate and other files.
    pub attachments: Vec<AttachmentOut>,
}

fn blank(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

/// A website as typed: "example.com" becomes "https://example.com". Only
/// http and https links with a real host are kept.
pub(crate) fn website(s: &str) -> Result<Option<String>, ApiError> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let full = if s.starts_with("https://") || s.starts_with("http://") {
        s.to_string()
    } else if s.contains("://") || s.contains(':') && !s.contains('.') {
        return Err(ApiError::invalid(
            "a website starts with https://".to_string(),
        ));
    } else {
        format!("https://{s}")
    };
    let check = full.replacen("http://", "https://", 1);
    if !housewright_core::warranty::is_safe_link(&check) {
        return Err(ApiError::invalid(format!(
            "'{s}' does not look like a website"
        )));
    }
    Ok(Some(full))
}

fn date_in(s: &str) -> Result<Option<Date>, ApiError> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    s.parse()
        .map(Some)
        .map_err(|e| ApiError::invalid(format!("'{s}' is not a date: {e}")))
}

fn credential(
    old: Option<Credential>,
    number: Option<String>,
    expires: Option<String>,
) -> Result<Option<Credential>, ApiError> {
    if number.is_none() && expires.is_none() {
        return Ok(old);
    }
    let num = match number {
        Some(n) => n.trim().to_string(),
        None => old
            .as_ref()
            .map(|c| c.number.value.clone())
            .unwrap_or_default(),
    };
    let exp = match expires {
        Some(e) => date_in(&e)?,
        None => old.as_ref().and_then(|c| c.expires),
    };
    if num.is_empty() && exp.is_none() {
        return Ok(None);
    }
    Ok(Some(Credential {
        number: Flagged {
            value: num,
            sensitivity: old
                .as_ref()
                .map(|c| c.number.sensitivity)
                .unwrap_or_default(),
        },
        expires: exp,
    }))
}

impl Api {
    pub(crate) fn contractor_call(
        &mut self,
        cmd: &str,
        a: Value,
    ) -> Option<Result<Value, ApiError>> {
        Some(match cmd {
            "contractors" => self.contractors().and_then(ok),
            "contractor" => args(a).and_then(|a: IdArgs| ok(self.contractor_page(&a.id)?)),
            "save_contractor" => args(a).and_then(|a: ContractorIn| {
                self.save_contractor(a)?;
                ok(self.contractors()?)
            }),
            "rate_contractor" => args(a).and_then(|a: RateArgs| {
                self.rate_contractor(a)?;
                ok(())
            }),
            "add_contractor_note" => args(a).and_then(|a: NoteArgs| {
                let me = self.me()?;
                if !me.role.can_edit_plan() {
                    return Err(ApiError::invalid(
                        "only household members can do this".to_string(),
                    ));
                }
                let id: ContractorId = parse_id(&a.id, "contractor")?;
                let _: Contractor = self.store.fetch(&id.to_string())?;
                let text = a.text.trim().to_string();
                if text.is_empty() {
                    return Err(ApiError::invalid("write the note first".to_string()));
                }
                if text.chars().count() > 4000 {
                    return Err(ApiError::invalid(
                        "a note is at most 4,000 characters".to_string(),
                    ));
                }
                let now = self.store.now();
                self.store.append(&ContractorNote {
                    id: ContractorNoteId::new(),
                    contractor: id,
                    by: me.id,
                    at: now,
                    text,
                })?;
                ok(())
            }),
            "remove_contractor_note" => args(a).and_then(|a: IdArgs| {
                let me = self.me()?;
                let id: ContractorNoteId = parse_id(&a.id, "note")?;
                let n: ContractorNote = self.store.fetch(&id.to_string())?;
                if n.by != me.id && me.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "only whoever wrote a note, or an owner, can remove it".to_string(),
                    ));
                }
                self.store
                    .delete(EntityKind::ContractorNote, &id.to_string())?;
                ok(())
            }),
            "contractor_settings" => self.contractor_settings().and_then(ok),
            "set_contractor_settings" => args(a).and_then(|a: SettingsArgs| {
                if self.me()?.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "only an owner can change this".to_string(),
                    ));
                }
                let mut h = self.household()?;
                h.limited_see_opinions = a.limited_see_opinions;
                self.store.put(&h)?;
                ok(self.contractor_settings()?)
            }),
            "delete_contractor" => args(a).and_then(|a: IdArgs| {
                if !self.me()?.role.can_edit_plan() {
                    return Err(ApiError::invalid(
                        "only household members can do this".to_string(),
                    ));
                }
                let id: ContractorId = parse_id(&a.id, "contractor")?;
                let _: Contractor = self.store.fetch(&id.to_string())?;
                // Their jobs stay in the history; they just lose the name.
                self.store.delete(EntityKind::Contractor, &id.to_string())?;
                ok(())
            }),
            _ => return None,
        })
    }

    fn contractor_settings(&self) -> Result<ContractorSettingsOut, ApiError> {
        Ok(ContractorSettingsOut {
            limited_see_opinions: self.household()?.limited_see_opinions,
            can_change: self.me()?.role == Role::Owner,
        })
    }

    /// Whether this person sees the household's opinions (D-155).
    fn sees_opinions(&self, me: &Member) -> Result<bool, ApiError> {
        Ok(me.role.can_edit_plan()
            || (me.role == Role::Limited && self.household()?.limited_see_opinions))
    }

    fn opinion_out(
        &self,
        c: &Contractor,
        ratings: &[ContractorRating],
        notes: &[ContractorNote],
        me: &Member,
    ) -> PrivateOut {
        let o = contractors::opinion(c, ratings);
        let mine = o.of(me.id);
        let mut rs: Vec<RatingOut> = o
            .ratings
            .iter()
            .map(|r| RatingOut {
                member_id: Some(r.member.to_string()),
                name: self.store.member_name(r.member),
                rating: r.rating,
                would_hire_again: r.would_hire_again,
                at: Some(r.at),
                mine: r.member == me.id,
            })
            .collect();
        if let Some((rating, again)) = o.earlier {
            rs.push(RatingOut {
                member_id: None,
                name: "Saved before ratings were per person".into(),
                rating,
                would_hire_again: again,
                at: None,
                mine: false,
            });
        }
        let mut ns: Vec<NoteOut> = notes
            .iter()
            .filter(|n| n.contractor == c.id)
            .map(|n| NoteOut {
                id: Some(n.id.to_string()),
                by: Some(self.store.member_name(n.by)),
                at: Some(n.at),
                text: n.text.clone(),
                can_remove: n.by == me.id || me.role == Role::Owner,
            })
            .collect();
        ns.sort_by_key(|n| std::cmp::Reverse(n.at));
        if let Some(t) = c.private_notes.as_deref().filter(|t| !t.trim().is_empty()) {
            ns.push(NoteOut {
                id: None,
                by: None,
                at: None,
                text: t.to_string(),
                can_remove: false,
            });
        }
        PrivateOut {
            average: o.average,
            count: o.count,
            yes: o.yes,
            no: o.no,
            would_hire_again: o.would_hire_again(),
            rating: mine.and_then(|r| r.rating),
            my_would_hire_again: mine.and_then(|r| r.would_hire_again),
            ratings: rs,
            notes: ns,
            can_rate: me.role.can_edit_plan(),
        }
    }

    fn rate_contractor(&mut self, a: RateArgs) -> Result<(), ApiError> {
        let me = self.me()?;
        if !me.role.can_edit_plan() {
            return Err(ApiError::invalid(
                "only household members can do this".to_string(),
            ));
        }
        let id: ContractorId = parse_id(&a.id, "contractor")?;
        let _: Contractor = self.store.fetch(&id.to_string())?;
        let rid = ContractorRating::id_for(id, me.id);
        let old: Option<ContractorRating> = self.store.fetch(&rid.to_string()).ok();
        let rating = match a.rating {
            Some(0) => None,
            Some(r @ 1..=5) => Some(r),
            Some(_) => return Err(ApiError::invalid("a rating is 1 to 5".to_string())),
            None => old.as_ref().and_then(|r| r.rating),
        };
        let again = match a.would_hire_again.as_deref() {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            Some("") => None,
            Some(x) => return Err(ApiError::invalid(format!("'{x}' is not yes or no"))),
            None => old.as_ref().and_then(|r| r.would_hire_again),
        };
        if old
            .as_ref()
            .is_some_and(|o| o.rating == rating && o.would_hire_again == again)
        {
            return Ok(());
        }
        let now = self.store.now();
        self.store.put(&ContractorRating {
            id: rid,
            contractor: id,
            member: me.id,
            rating,
            would_hire_again: again,
            at: now,
        })?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn contractor_out(
        &self,
        c: Contractor,
        jobs: &BTreeMap<ContractorId, Vec<contractors::Job>>,
        today: Date,
        me: &Member,
        see_private: bool,
        ratings: &[ContractorRating],
        notes: &[ContractorNote],
    ) -> ContractorOut {
        let see_sensitive = me.role.can_see_sensitive();
        let cred = |x: Option<Credential>| {
            x.map(|x| {
                let state = match x.expires {
                    None => "no_date",
                    Some(e) if e < today => "ended",
                    Some(e)
                        if housewright_core::warranty::days_left(e, today)
                            <= CREDENTIAL_SOON_DAYS =>
                    {
                        "ending_soon"
                    }
                    Some(_) => "ok",
                };
                CredentialOut {
                    number: (x.number.sensitivity == Sensitivity::Normal || see_sensitive)
                        .then_some(x.number.value)
                        .filter(|n| !n.is_empty()),
                    expires: x.expires,
                    state,
                }
            })
        };
        let private = c
            .notes
            .as_ref()
            .is_some_and(|n| n.sensitivity == Sensitivity::Sensitive);
        let js = jobs.get(&c.id).map(Vec::as_slice).unwrap_or(&[]);
        let private_out = see_private.then(|| self.opinion_out(&c, ratings, notes, me));
        let links = look_up(&c);
        ContractorOut {
            id: c.id.to_string(),
            name: c.name,
            company: c.company,
            trades: c.trades,
            phone: c.phone,
            email: c.email,
            website: c.website,
            service_area: c.service_area,
            notes: c
                .notes
                .filter(|_| !private || see_sensitive)
                .map(|n| n.value),
            notes_private: private,
            emergency: c.emergency,
            licence: cred(c.licence),
            insurance: cred(c.insurance),
            private: private_out,
            look_up: links,
            jobs: js.len(),
            spent: js.iter().map(|j| j.total).sum(),
        }
    }

    /// Everyone's ratings and notes, read only for someone who may see
    /// them.
    #[allow(clippy::type_complexity)]
    fn opinions(
        &self,
        see: bool,
    ) -> Result<(Vec<ContractorRating>, Vec<ContractorNote>), ApiError> {
        if !see {
            return Ok((vec![], vec![]));
        }
        Ok((self.store.list()?, self.store.list()?))
    }

    fn contractors(&self) -> Result<Vec<ContractorOut>, ApiError> {
        let me = self.me()?;
        let p = self.first_property()?;
        let today = self.today_in(&p.time_zone)?;
        let jobs = contractors::jobs(&self.store)?;
        let see = self.sees_opinions(&me)?;
        let (ratings, notes) = self.opinions(see)?;
        let mut v: Vec<Contractor> = self.store.list()?;
        v.sort_by_key(|c| c.name.to_lowercase());
        Ok(v.into_iter()
            .map(|c| self.contractor_out(c, &jobs, today, &me, see, &ratings, &notes))
            .collect())
    }

    fn contractor_page(&self, id: &str) -> Result<ContractorPage, ApiError> {
        let id: ContractorId = parse_id(id, "contractor")?;
        let c: Contractor = self.store.fetch(&id.to_string())?;
        let me = self.me()?;
        let p = self.first_property()?;
        let today = self.today_in(&p.time_zone)?;
        let mut all = contractors::jobs(&self.store)?;
        let rooms: BTreeMap<RoomId, String> = self
            .store
            .list::<Room>()?
            .into_iter()
            .map(|r| (r.id, r.name))
            .collect();
        let see = me.role.can_see_sensitive();
        let sensitive_items: Vec<ItemId> = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| i.sensitivity == Sensitivity::Sensitive)
            .map(|i| i.id)
            .collect();
        let jobs = all
            .get(&id)
            .map(|js| {
                js.iter()
                    .map(|j| {
                        let hide = !see && j.item.is_some_and(|i| sensitive_items.contains(&i));
                        JobOut {
                            completion_id: j.completion.to_string(),
                            task_id: j.task.to_string(),
                            task_title: j.task_title.clone(),
                            at: j.at,
                            item_id: j.item.filter(|_| !hide).map(|i| i.to_string()),
                            item_name: if hide {
                                Some("Something marked private".into())
                            } else {
                                j.item_name.clone()
                            },
                            room_name: j
                                .room
                                .and_then(|r| rooms.get(&r).cloned())
                                .filter(|_| !hide),
                            costs: j
                                .lines
                                .iter()
                                .map(|l| CostLineOut {
                                    kind: l.kind,
                                    minor: l.amount.minor,
                                    currency: l.amount.currency.clone(),
                                })
                                .collect(),
                            total: j.total,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let attachments = self
            .store
            .attachments_about(&EntityRef {
                kind: EntityKind::Contractor,
                id: id.to_string(),
            })?
            .iter()
            .filter(|a| see || a.sensitivity == Sensitivity::Normal)
            .map(records::attachment_out)
            .collect();
        let currency = self.household()?.currency().to_string();
        let jobs_map = std::mem::take(&mut all);
        let see_op = self.sees_opinions(&me)?;
        let (ratings, notes) = self.opinions(see_op)?;
        Ok(ContractorPage {
            contractor: self.contractor_out(c, &jobs_map, today, &me, see_op, &ratings, &notes),
            jobs,
            currency,
            attachments,
        })
    }

    pub(crate) fn save_contractor(&mut self, a: ContractorIn) -> Result<ContractorId, ApiError> {
        let me = self.me()?;
        if !me.role.can_edit_plan() {
            return Err(ApiError::invalid(
                "only household members can do this".to_string(),
            ));
        }
        let name = a.name.trim().to_string();
        if name.is_empty() {
            return Err(ApiError::invalid("give it a name".to_string()));
        }
        let existing: Option<Contractor> = match &a.id {
            Some(id) => Some(
                self.store
                    .fetch(&parse_id::<ContractorId>(id, "contractor")?.to_string())?,
            ),
            None => None,
        };
        let old = |f: fn(&Contractor) -> Option<String>| existing.as_ref().and_then(f);
        let keep_or = |v: Option<String>, f: fn(&Contractor) -> Option<String>| match v {
            Some(v) => blank(Some(v)),
            None => old(f),
        };
        let notes = blank(a.notes).map(|n| Flagged {
            value: n,
            sensitivity: if a.notes_private {
                Sensitivity::Sensitive
            } else {
                Sensitivity::Normal
            },
        });
        let website = match a.website {
            Some(w) => website(&w)?,
            None => old(|c| c.website.clone()),
        };
        // Ratings are per person now (D-155): the form's rating and "would
        // hire again" are this person's own (saved below); the contractor's
        // older shared fields are kept as they were.
        if let Some(r) = a.private_rating
            && r > 5
        {
            return Err(ApiError::invalid("a rating is 1 to 5".to_string()));
        }
        if let Some(x) = a.would_hire_again.as_deref()
            && !matches!(x, "yes" | "no" | "")
        {
            return Err(ApiError::invalid(format!("'{x}' is not yes or no")));
        }
        let c = Contractor {
            id: existing.as_ref().map(|c| c.id).unwrap_or_default(),
            name,
            company: keep_or(a.company, |c| c.company.clone()),
            trades: a
                .trades
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            phone: blank(a.phone),
            email: blank(a.email),
            website,
            service_area: keep_or(a.service_area, |c| c.service_area.clone()),
            licence: credential(
                existing.as_ref().and_then(|c| c.licence.clone()),
                a.licence_number,
                a.licence_expires,
            )?,
            insurance: credential(
                existing.as_ref().and_then(|c| c.insurance.clone()),
                a.insurance_number,
                a.insurance_expires,
            )?,
            private_rating: existing.as_ref().and_then(|c| c.private_rating),
            notes,
            emergency: a.emergency,
            would_hire_again: existing.as_ref().and_then(|c| c.would_hire_again),
            private_notes: existing.as_ref().and_then(|c| c.private_notes.clone()),
        };
        self.store.put(&c)?;
        if a.private_rating.is_some() || a.would_hire_again.is_some() {
            self.rate_contractor(RateArgs {
                id: c.id.to_string(),
                rating: a.private_rating,
                would_hire_again: a.would_hire_again,
            })?;
        }
        if let Some(t) = a.private_notes.filter(|t| !t.trim().is_empty()) {
            self.call(
                "add_contractor_note",
                serde_json::json!({"id": c.id.to_string(), "text": t}),
            )?;
        }
        Ok(c.id)
    }
}
