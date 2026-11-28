//! A move-in or move-out inspection as a printable document (Phase 12,
//! D-186): a cover with the property, unit, date and tenant, one section
//! per room (a table of lines with condition and notes, then the photos),
//! and a sign-off page with the names and dates given plus blank lines to
//! sign by hand. When it is compared with an earlier inspection, a
//! side-by-side section lists every line whose condition or note changed.
//!
//! All household and tenant text is printed as plain strings by the
//! typesetter (`typeset::lit`), like everything else the binder prints.

use std::collections::BTreeMap;

use housewright_core::ids::AttachmentId;
use housewright_core::landlord::{self, Inspection};

use crate::doc::{Block, Document, Edition, Photo, Section, Volume};
use crate::text;

/// What the document needs besides the inspection itself.
pub struct InspectionInfo<'a> {
    pub property_name: &'a str,
    pub unit_name: Option<&'a str>,
    /// Photo attachment ids to their content hash (for `img/<sha>.jpg`).
    pub photos: &'a BTreeMap<AttachmentId, String>,
    /// The inspection this one is compared with.
    pub before: Option<&'a Inspection>,
}

fn cond(c: Option<landlord::Condition>) -> String {
    c.map(|c| c.label().to_string())
        .unwrap_or_else(|| "Not checked".into())
}

pub fn document(insp: &Inspection, info: &InspectionInfo) -> Document {
    let mut sections = Vec::new();
    let place = match info.unit_name {
        Some(u) => format!("{}, {u}", info.property_name),
        None => info.property_name.to_string(),
    };
    let mut cover = Section::new("cover", "Cover", insp.kind.label());
    let mut lines = vec![place.clone(), format!("Date: {}", text::date(insp.date))];
    if let Some(t) = insp.tenant.as_deref().filter(|t| !t.trim().is_empty()) {
        lines.push(format!("Tenant: {t}"));
    }
    if let Some(b) = info.before {
        lines.push(format!(
            "Compared with the {} of {}",
            b.kind.label().to_lowercase(),
            text::date(b.date)
        ));
    }
    cover.push(Block::Cover {
        title: insp.kind.label().into(),
        subtitle: place.clone(),
        lines,
    });
    cover.push(Block::Para {
        text: "The condition of each room, line by line, as found on the date above. Conditions are Good, Fair, Poor or Damaged; notes say what was seen. Photos follow each room.".into(),
    });
    if let Some(n) = insp.notes.as_deref().filter(|n| !n.trim().is_empty()) {
        cover.push(Block::Heading {
            text: "Notes".into(),
        });
        cover.push(Block::Para { text: n.into() });
    }
    sections.push(cover);

    for (i, r) in insp.rooms.iter().enumerate() {
        let mut s = Section::new(format!("room:{i}"), r.name.clone(), r.name.clone());
        let rows: Vec<Vec<String>> = r
            .entries
            .iter()
            .map(|e| vec![e.label.clone(), cond(e.condition), e.note.clone()])
            .collect();
        if rows.is_empty() {
            s.push(Block::Note {
                text: "Nothing listed for this room.".into(),
            });
        } else {
            s.push(Block::Table {
                columns: vec!["".into(), "Condition".into(), "Notes".into()],
                rows,
            });
        }
        let photos: Vec<Photo> = r
            .entries
            .iter()
            .flat_map(|e| {
                e.photos.iter().filter_map(|a| {
                    info.photos.get(a).map(|sha| Photo {
                        file: format!("img/{sha}.jpg"),
                        caption: e.label.clone(),
                    })
                })
            })
            .collect();
        if !photos.is_empty() {
            s.push(Block::Photos { photos });
        }
        sections.push(s);
    }

    if let Some(before) = info.before {
        let mut s = Section::new(
            "compare",
            "Changes",
            "What changed since the earlier inspection",
        );
        let rows: Vec<Vec<String>> = landlord::compare(before, insp)
            .into_iter()
            .filter(|r| r.changed)
            .map(|r| {
                vec![
                    format!("{}: {}", r.room, r.label),
                    format!(
                        "{}{}",
                        cond(r.before),
                        if r.before_note.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", r.before_note)
                        }
                    ),
                    format!(
                        "{}{}{}",
                        cond(r.after),
                        if r.after_note.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", r.after_note)
                        },
                        if r.worse { " (worse)" } else { "" }
                    ),
                ]
            })
            .collect();
        if rows.is_empty() {
            s.push(Block::Para {
                text: "Nothing changed: every line is as it was.".into(),
            });
        } else {
            s.push(Block::Table {
                columns: vec!["".into(), text::date(before.date), text::date(insp.date)],
                rows,
            });
        }
        sections.push(s);
    }

    let mut sign = Section::new("signoff", "Sign-off", "Agreed by");
    sign.push(Block::Para {
        text: "By signing, each person agrees this is a fair record of the condition on the date above. Anyone who disagrees with a line can write why next to it.".into(),
    });
    if !insp.signatures.is_empty() {
        sign.push(Block::Table {
            columns: vec!["Name".into(), "As".into(), "Date".into()],
            rows: insp
                .signatures
                .iter()
                .map(|g| vec![g.name.clone(), g.role.clone(), text::date(g.date)])
                .collect(),
        });
    }
    for who in ["Owner or agent", "Tenant", "Tenant"] {
        sign.push(Block::WriteIn {
            label: format!("{who}: signature and date"),
        });
    }
    sections.push(sign);

    Document {
        edition: Edition::Inspection,
        volume: Volume::Main,
        title: format!("{}: {place}", insp.kind.label()),
        sections,
    }
}
