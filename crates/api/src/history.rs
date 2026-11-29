//! Bringing old records in (D-318): `history_import_preview` says what each
//! row of a spreadsheet would become and writes nothing; `history_import`
//! writes the same plan in one batch.

use housewright_core::history_import::{self, Applied, Outcome, PlannedRow};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

#[derive(Deserialize)]
pub struct HistoryImportArgs {
    /// The file's text (CSV).
    pub csv: String,
}

#[derive(Serialize)]
pub struct HistoryPreviewOut {
    pub rows: Vec<PlannedRow>,
    pub completions: usize,
    pub notes: usize,
    pub already: usize,
    pub skipped: usize,
    /// Columns that will go into notes as "Header: value".
    pub extra_columns: Vec<String>,
}

impl Api {
    pub(crate) fn history_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        let a: HistoryImportArgs = args(a)?;
        self.need_writer()?;
        let p = self.focus_property()?;
        let plan = history_import::plan(&self.store, p.id, &a.csv)?;
        match cmd {
            "history_import_preview" => ok(HistoryPreviewOut {
                completions: plan.count(|o| matches!(o, Outcome::Completion { .. })),
                notes: plan
                    .count(|o| matches!(o, Outcome::NoteOnThing { .. } | Outcome::NoteOnHouse)),
                already: plan.count(|o| matches!(o, Outcome::AlreadyRecorded)),
                skipped: plan.count(|o| matches!(o, Outcome::Skipped { .. })),
                extra_columns: plan.columns.extra.iter().map(|(_, h)| h.clone()).collect(),
                rows: plan.rows,
            }),
            "history_import" => {
                let currency = self.household()?.currency().to_string();
                let applied: Applied = self
                    .store
                    .batch(|s| history_import::apply(s, p.id, &plan, &currency))?;
                ok(applied)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }
}
