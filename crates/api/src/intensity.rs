//! How thorough the plan is (D-325): `intensity` reads the household's level,
//! `set_intensity` changes it and rescales the tasks that still follow their
//! recommendation. New tasks from templates get the level when added.

use housewright_core::intensity::{self, Intensity};
use housewright_core::model::*;
use housewright_core::schedule::Schedule;
use serde::Serialize;
use serde_json::Value;

use crate::library::merged;
use crate::*;

#[derive(Serialize)]
pub struct IntensityOut {
    pub level: Intensity,
    /// Tasks whose interval changed.
    pub changed: usize,
    /// Tasks left as they are because the person set the interval.
    pub kept: usize,
}

impl Api {
    pub(crate) fn intensity_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "intensity" => ok(IntensityOut {
                level: self.household()?.intensity.unwrap_or_default(),
                changed: 0,
                kept: 0,
            }),
            "set_intensity" => {
                self.need_writer()?;
                let level: Intensity =
                    serde_json::from_value(a.get("level").cloned().unwrap_or(Value::Null))
                        .map_err(|_| {
                            ApiError::invalid("choose relaxed, standard or thorough".to_string())
                        })?;
                let mut h = self.household()?;
                h.intensity = (level != Intensity::Standard).then_some(level);
                self.store.put(&h)?;
                let (changed, kept) = self.apply_intensity()?;
                ok(IntensityOut {
                    level,
                    changed,
                    kept,
                })
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    /// After tasks are added from templates: give them the household's
    /// level (nothing to do at standard).
    pub(crate) fn apply_intensity_if_set(&mut self) -> Result<(), ApiError> {
        if self.household()?.intensity.unwrap_or_default() != Intensity::Standard {
            self.apply_intensity()?;
        }
        Ok(())
    }

    /// The schedule a task's template (or, if chosen, its manufacturer)
    /// recommends; `None` for a task not from a template.
    pub(crate) fn recommended_schedule(&self, t: &Task) -> Option<Schedule> {
        let r = t.template.as_ref()?;
        let generic = self
            .library
            .resolve(&r.template)
            .ok()?
            .tasks
            .into_iter()
            .find(|x| x.key == r.task)?;
        if let Some(g) = &t.guidance
            && g.follows == Follows::Maker
        {
            let lib = &self.appliances().lib;
            if let Some(f) = lib.family(&g.family)
                && let Some(ov) = f.tasks.iter().find(|o| o.key == r.task)
            {
                let brand = lib
                    .brands
                    .get(&f.brand)
                    .map(|b| b.name.clone())
                    .unwrap_or_default();
                return Some(merged(&generic, ov, &brand).schedule);
            }
        }
        Some(generic.schedule)
    }

    /// Bring every task to the household's level (D-325). Returns how many
    /// changed and how many were left because their interval is the
    /// person's own. Called after a change of level and after tasks are
    /// added from templates.
    pub(crate) fn apply_intensity(&mut self) -> Result<(usize, usize), ApiError> {
        let level = self.household()?.intensity.unwrap_or_default();
        let mut changed = 0;
        let mut kept = 0;
        for mut t in self.store.list::<Task>()? {
            let Some(rec) = self.recommended_schedule(&t) else {
                continue;
            };
            if intensity::scale(&rec, level).is_none()
                || t.priority == housewright_core::priority::PriorityClass::LifeSafety
            {
                continue;
            }
            match intensity::rescale(&t.schedule, &rec, t.priority, level) {
                Some(s) => {
                    t.schedule = s;
                    self.store.put(&t)?;
                    changed += 1;
                }
                None => {
                    let at_level = intensity::scale(&rec, level).as_ref() == Some(&t.schedule);
                    if !at_level {
                        kept += 1;
                    }
                }
            }
        }
        Ok((changed, kept))
    }
}
