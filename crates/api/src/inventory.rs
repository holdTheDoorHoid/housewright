//! The master inventory (D-157): every thing in the house, belongings as
//! well as systems, with what matters to an insurer, and the per-thing
//! "include in the insurance inventory" choice.

use std::collections::BTreeMap;

use housewright_core::costs;
use housewright_core::ids::*;
use housewright_core::inventory::{self, BELONGINGS};
use housewright_core::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

#[derive(Serialize)]
pub struct CategoryOut {
    pub id: String,
    pub label: String,
    /// A belongings category (no maintenance template needed).
    pub belonging: bool,
}

#[derive(Serialize)]
pub struct InventoryRow {
    pub id: String,
    pub name: String,
    pub room_id: Option<String>,
    pub room_name: Option<String>,
    pub category: Option<String>,
    pub category_label: Option<String>,
    pub belonging: bool,
    pub make: Option<String>,
    pub model: Option<String>,
    /// Minor units, in the household's currency (other currencies are
    /// left out of the totals).
    pub value: Option<i64>,
    pub price: Option<i64>,
    pub insured: bool,
    pub insured_by_default: bool,
    /// The household chose (rather than the default).
    pub chosen: bool,
    pub has_photo: bool,
    pub has_receipt: bool,
    pub has_serial: bool,
    pub private: bool,
}

#[derive(Serialize)]
pub struct InventoryOut {
    pub currency: String,
    pub rows: Vec<InventoryRow>,
    pub rooms: Vec<IdName>,
    /// The belongings categories first, then the template categories in
    /// use.
    pub categories: Vec<CategoryOut>,
    pub total_value: i64,
    pub total_price: i64,
    pub insured: usize,
    /// Things marked private, not shown to this person.
    pub hidden: usize,
}

#[derive(Serialize)]
pub struct IdName {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
pub struct BelongingIn {
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub room_id: Option<String>,
    /// Amounts as typed ("1,299.99").
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub price: Option<String>,
    #[serde(default)]
    pub make: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub purchased: Option<String>,
}

#[derive(Serialize)]
pub struct BelongingOut {
    pub item_id: String,
}

/// The words for a template category.
fn category_label(c: &str) -> String {
    if let Some(l) = inventory::belonging_label(c) {
        return l.to_string();
    }
    match c {
        "heating_cooling" => "Heating and cooling".into(),
        other => {
            let s = other.replace('_', " ");
            let mut ch = s.chars();
            match ch.next() {
                Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        }
    }
}

fn blank(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

impl Api {
    pub(crate) fn inventory_call(
        &mut self,
        cmd: &str,
        a: Value,
    ) -> Option<Result<Value, ApiError>> {
        Some(match cmd {
            "inventory" => self.inventory().and_then(ok),
            "add_belonging" => args(a).and_then(|a: BelongingIn| ok(self.add_belonging(a)?)),
            _ => return None,
        })
    }

    fn inventory(&self) -> Result<InventoryOut, ApiError> {
        let me = self.me()?;
        if !me.role.can_edit_plan() {
            return Err(ApiError::invalid(
                "ask the household's owner for the inventory".to_string(),
            ));
        }
        let see = me.role.can_see_sensitive();
        let currency = self.household()?.currency().to_string();
        let rooms = self.room_names()?;
        let mut photos: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        for at in self.store.list::<Attachment>()? {
            if at.about.kind != EntityKind::Item {
                continue;
            }
            let e = photos.entry(at.about.id.clone()).or_default();
            match at.kind {
                AttachmentKind::Photo => e.0 = true,
                AttachmentKind::Receipt => e.1 = true,
                _ => {}
            }
        }
        let mut rows = Vec::new();
        let mut hidden = 0;
        let mut used: Vec<String> = Vec::new();
        let (mut total_value, mut total_price, mut insured) = (0, 0, 0);
        let scope = self.scope()?;
        for i in self.store.list::<Item>()? {
            if !Self::in_scope(scope, i.property) {
                continue;
            }
            let private = i.sensitivity == Sensitivity::Sensitive;
            if private && !see {
                hidden += 1;
                continue;
            }
            let amount = |m: &Option<Money>| {
                m.as_ref()
                    .filter(|m| m.currency == currency)
                    .map(|m| m.minor)
            };
            let on = inventory::insured(&i);
            if on {
                insured += 1;
                total_value += amount(&i.value).unwrap_or(0);
                total_price += amount(&i.price).unwrap_or(0);
            }
            if let Some(c) = &i.category
                && !inventory::is_belonging(Some(c))
                && !used.contains(c)
            {
                used.push(c.clone());
            }
            let (has_photo, has_receipt) =
                photos.get(&i.id.to_string()).copied().unwrap_or_default();
            rows.push(InventoryRow {
                id: i.id.to_string(),
                name: i.name.clone(),
                room_id: i.room.map(|r| r.to_string()),
                room_name: i.room.and_then(|r| rooms.get(&r).cloned()),
                category_label: i.category.as_deref().map(category_label),
                belonging: inventory::is_belonging(i.category.as_deref()),
                category: i.category.clone(),
                make: i.make.clone(),
                model: i.model.clone(),
                value: amount(&i.value),
                price: amount(&i.price),
                insured: on,
                insured_by_default: inventory::insured_by_default(&i),
                chosen: i.insure.is_some(),
                has_photo,
                has_receipt,
                has_serial: i.serial.is_some(),
                private,
            });
        }
        rows.sort_by(|a, b| {
            a.room_name
                .is_none()
                .cmp(&b.room_name.is_none())
                .then(a.room_name.cmp(&b.room_name))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        used.sort();
        let mut categories: Vec<CategoryOut> = BELONGINGS
            .iter()
            .map(|(id, l)| CategoryOut {
                id: id.to_string(),
                label: l.to_string(),
                belonging: true,
            })
            .collect();
        categories.extend(used.into_iter().map(|c| CategoryOut {
            label: category_label(&c),
            id: c,
            belonging: false,
        }));
        let mut room_list: Vec<IdName> = rooms
            .into_iter()
            .map(|(id, name)| IdName {
                id: id.to_string(),
                name,
            })
            .collect();
        room_list.sort_by_key(|r| r.name.to_lowercase());
        Ok(InventoryOut {
            currency,
            rows,
            rooms: room_list,
            categories,
            total_value,
            total_price,
            insured,
            hidden,
        })
    }

    /// Add a belonging: no maintenance template, no tasks (D-157).
    fn add_belonging(&mut self, a: BelongingIn) -> Result<BelongingOut, ApiError> {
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
        if !inventory::is_belonging(Some(a.category.as_str())) {
            return Err(ApiError::invalid(format!(
                "'{}' is not a belongings category",
                a.category
            )));
        }
        let p = self.focus_property()?;
        let room = match blank(a.room_id) {
            Some(r) => {
                let id: RoomId = parse_id(&r, "room")?;
                let _: Room = self.store.fetch(&id.to_string())?;
                Some(id)
            }
            None => None,
        };
        let currency = self.household()?.currency().to_string();
        let amount = |raw: Option<String>| -> Result<Option<Money>, ApiError> {
            let Some(raw) = blank(raw) else {
                return Ok(None);
            };
            let minor = costs::parse_amount(&raw).ok_or_else(|| {
                ApiError::invalid(format!("'{raw}' is not an amount, like 1299.99"))
            })?;
            Ok(Some(costs::money(minor, &currency)))
        };
        let purchased = match blank(a.purchased) {
            Some(d) => Some(
                d.parse()
                    .map_err(|e| ApiError::invalid(format!("'{d}' is not a date: {e}")))?,
            ),
            None => None,
        };
        let item = Item {
            id: ItemId::new(),
            property: p.id,
            room,
            parent: None,
            name,
            category: Some(a.category),
            make: blank(a.make),
            model: blank(a.model),
            serial: blank(a.serial).map(Flagged::normal),
            purchased,
            installed: None,
            warranty: None,
            location_note: None,
            template: None,
            extra_fields: vec![],
            custom: Default::default(),
            sensitivity: Sensitivity::Normal,
            price: amount(a.price)?,
            value: amount(a.value)?,
            family: None,
            insure: None,
        };
        self.store.put(&item)?;
        Ok(BelongingOut {
            item_id: item.id.to_string(),
        })
    }
}
