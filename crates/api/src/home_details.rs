//! Home details (D-368): one screen to see and change what first run and the
//! home questions set up: the ZIP code, this home's name, your own name, the
//! household's name and the time zone.
//!
//! Who may change what follows the existing rules: the property is changed
//! by anyone who may change the plan (`save_property`, `onboard`); the
//! household's name and time zone only by an owner (like the household
//! settings `set_contractor_settings` and `set_member_helper`); a person's
//! name only by that person. Nobody can rename another member: the only
//! name command writes the device's own member record.

use housewright_core::landlord::clean_text;
use housewright_core::model::*;
use housewright_core::profile::Profile;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// The household and home names are capped like a property's name.
const NAME_MAX: usize = 120;

#[derive(Serialize)]
pub struct HomeDetailsOut {
    pub property_id: String,
    /// This home's name (the property in view).
    pub home_name: String,
    /// The five-digit ZIP code, if answered.
    pub zip: Option<String>,
    pub climate: Option<ClimateOut>,
    pub my_name: String,
    pub household_name: String,
    /// The property's time zone: its due dates and reminder times follow it.
    pub time_zone: String,
    /// The household's, the default for a new property.
    pub household_time_zone: String,
    /// The saved answers to the home questions, if any.
    pub profile: Option<Profile>,
    pub can: HomeDetailsCan,
}

/// What this device's member may change; the commands check the same.
#[derive(Serialize)]
pub struct HomeDetailsCan {
    /// The ZIP code, the home's name and the answers (owners and members).
    pub home: bool,
    /// The household's name and the time zone (owners).
    pub household: bool,
    /// Their own name (any person).
    pub my_name: bool,
}

#[derive(Deserialize)]
struct NameIn {
    name: String,
}

#[derive(Deserialize)]
struct ZoneIn {
    time_zone: String,
}

#[derive(Deserialize)]
struct ZipIn {
    #[serde(default)]
    zip: Option<String>,
}

pub(crate) const HOME_DETAILS_COMMANDS: &[&str] = &[
    "home_details",
    "set_zip",
    "set_my_name",
    "set_household_name",
    "set_time_zone",
];

fn clean_name(s: &str, what: &str) -> Result<String, ApiError> {
    let name = clean_text(s, NAME_MAX, false).trim().to_string();
    if name.is_empty() {
        return Err(ApiError::invalid(format!("{what} is needed")));
    }
    Ok(name)
}

impl Api {
    pub(crate) fn home_details_call(
        &mut self,
        cmd: &str,
        a: Value,
    ) -> Option<Result<Value, ApiError>> {
        if !HOME_DETAILS_COMMANDS.contains(&cmd) {
            return None;
        }
        Some(self.home_details_dispatch(cmd, a))
    }

    fn home_details_dispatch(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "home_details" => ok(self.home_details()?),
            "set_zip" => {
                let a: ZipIn = args(a)?;
                self.set_zip(a.zip.as_deref().unwrap_or(""))?;
                ok(self.home_details()?)
            }
            "set_my_name" => {
                let a: NameIn = args(a)?;
                let mut me = self.me()?;
                if !me.kind.is_person() {
                    return Err(ApiError::invalid(
                        "Home Assistant's name is set when it is connected".to_string(),
                    ));
                }
                // Always this device's own member: there is no way to name
                // anyone else here.
                me.name = clean_name(&a.name, "your name")?;
                self.store.put(&me)?;
                ok(self.home_details()?)
            }
            "set_household_name" => {
                let a: NameIn = args(a)?;
                self.need_owner()?;
                let mut h = self.household()?;
                h.name = clean_name(&a.name, "a name for the household")?;
                self.store.put(&h)?;
                ok(self.home_details()?)
            }
            "set_time_zone" => {
                let a: ZoneIn = args(a)?;
                self.need_owner()?;
                let tz = a.time_zone.trim().to_string();
                if tz.is_empty() || jiff::tz::TimeZone::get(&tz).is_err() {
                    return Err(ApiError::invalid(format!(
                        "'{tz}' is not a time zone we know"
                    )));
                }
                let mut p = self.focus_property()?;
                let mut h = self.household()?;
                self.store.batch(|s| {
                    if p.time_zone != tz {
                        p.time_zone = tz.clone();
                        s.put(&p)?;
                    }
                    if h.time_zone != tz {
                        h.time_zone = tz.clone();
                        s.put(&h)?;
                    }
                    Ok(())
                })?;
                ok(self.home_details()?)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    fn need_owner(&self) -> Result<Member, ApiError> {
        let me = self.me()?;
        if me.role == Role::Owner {
            Ok(me)
        } else {
            Err(ApiError::invalid(
                "only an owner can change this".to_string(),
            ))
        }
    }

    fn home_details(&self) -> Result<HomeDetailsOut, ApiError> {
        let p = self.focus_property()?;
        let h = self.household()?;
        let me = self.me()?;
        let profile = self.store.profile(p.id)?;
        let zip = profile
            .as_ref()
            .and_then(|x| x.zip.as_ref())
            .map(|z| z.value.clone());
        let climate = zip.as_deref().and_then(climate_out);
        Ok(HomeDetailsOut {
            property_id: p.id.to_string(),
            home_name: p.name,
            zip,
            climate,
            my_name: me.name.clone(),
            household_name: h.name,
            time_zone: p.time_zone,
            household_time_zone: h.time_zone,
            profile,
            can: HomeDetailsCan {
                home: me.role.can_edit_plan(),
                household: me.role == Role::Owner,
                my_name: me.kind.is_person(),
            },
        })
    }

    /// Change only the ZIP code of the property in view, keeping every
    /// other answer. Empty clears it; the climate then goes back to the
    /// general one (`Store::save_profile`).
    fn set_zip(&mut self, zip: &str) -> Result<(), ApiError> {
        self.need_writer()?;
        let p = self.focus_property()?;
        let text = zip.trim();
        let value = if text.is_empty() {
            None
        } else {
            if housewright_core::climate::parse_zip(text).is_none() {
                return Err(ApiError::invalid(format!(
                    "'{text}' is not a five-digit ZIP code"
                )));
            }
            // As `onboard` stores it.
            Some(Flagged {
                value: text[..5].to_string(),
                sensitivity: Sensitivity::Normal,
            })
        };
        let mut profile = self
            .store
            .profile(p.id)?
            .unwrap_or_else(|| Profile::empty(p.id));
        profile.zip = value;
        self.store.save_profile(&profile)?;
        Ok(())
    }
}
