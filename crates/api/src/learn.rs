//! Learn the interval (D-340): `was_due` answers "was it due?" for a
//! completion; `decide_interval` accepts or keeps a suggested interval.

use housewright_core::learn::{self, WasDue};
use housewright_core::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

#[derive(Clone, Debug, Serialize)]
pub struct IntervalSuggestionOut {
    /// "4 months".
    pub every: String,
    /// "3 months".
    pub now: String,
    pub longer: bool,
    pub answers: usize,
}

#[derive(Deserialize)]
struct WasDueArgs {
    completion_id: String,
    answer: WasDue,
}

#[derive(Deserialize)]
struct DecideArgs {
    task_id: String,
    accept: bool,
}

impl Api {
    pub(crate) fn learn_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "was_due" => {
                let a: WasDueArgs = args(a)?;
                let cid: CompletionId = parse_id(&a.completion_id, "completion")?;
                let c: Completion = self.store.fetch(&cid.to_string())?;
                let t: Task = self.store.fetch(&c.task.to_string())?;
                if !learn::asks(&t.schedule, t.priority) {
                    return Err(ApiError::invalid(
                        "this job's interval is not learned (safety checks and seasonal jobs keep theirs)"
                            .to_string(),
                    ));
                }
                self.store.set_was_due(cid, a.answer)?;
                ok(self.task_detail(&t.id.to_string())?)
            }
            "decide_interval" => {
                let a: DecideArgs = args(a)?;
                self.need_writer()?;
                let mut t = self.task(&a.task_id)?;
                let answers = self.store.was_due_answers(t.id)?;
                let Some((last, _)) = answers.last().copied() else {
                    return Err(ApiError::invalid(
                        "there is no suggestion to decide".to_string(),
                    ));
                };
                if a.accept {
                    let all: Vec<WasDue> = answers.iter().map(|(_, w)| *w).collect();
                    let s = learn::suggest(&t.schedule, t.priority, &all).ok_or_else(|| {
                        ApiError::invalid("there is no suggestion to decide".to_string())
                    })?;
                    if let Some(new) = learn::with_interval(&t.schedule, s.every) {
                        t.schedule = new;
                        t.window = None;
                        self.store.put(&t)?;
                    }
                }
                self.store.mark_interval_reviewed(last)?;
                ok(self.task_detail(&t.id.to_string())?)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    /// The suggestion shown on a task, if two answers in a row agree.
    pub(crate) fn interval_suggestion(
        &self,
        t: &Task,
    ) -> Result<Option<IntervalSuggestionOut>, ApiError> {
        let answers: Vec<WasDue> = self
            .store
            .was_due_answers(t.id)?
            .into_iter()
            .map(|(_, w)| w)
            .collect();
        Ok(
            learn::suggest(&t.schedule, t.priority, &answers).and_then(|s| {
                Some(IntervalSuggestionOut {
                    every: s.every.to_string(),
                    now: learn::interval_of(&t.schedule)?.to_string(),
                    longer: s.longer,
                    answers: s.answers,
                })
            }),
        )
    }
}
