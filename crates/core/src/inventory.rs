//! The master inventory (D-157): everything in the house that matters for
//! insurance, not only the systems that need maintenance.
//!
//! Belongings (furniture, electronics, jewellery and the rest) are ordinary
//! things with one of the [`BELONGINGS`] categories and no maintenance
//! template. Each thing says whether it belongs in the insurance inventory
//! ([`insured`]); by default anything with a price or a value, and every
//! belonging, does.

use crate::model::Item;

/// The belongings categories: (id, label). The id is stored in
/// `item.category`; template categories ("plumbing", "appliances") are
/// separate and unchanged.
pub const BELONGINGS: &[(&str, &str)] = &[
    ("furniture", "Furniture"),
    ("electronics", "Electronics"),
    ("small_appliances", "Small appliances"),
    ("jewellery", "Jewellery and watches"),
    ("art", "Art and decor"),
    ("tools", "Tools and equipment"),
    ("bikes_sports", "Bikes and sports gear"),
    ("instruments", "Musical instruments"),
    ("collections", "Collections"),
    ("clothing", "Clothing (a total)"),
    ("books_media", "Books and media"),
    ("kitchenware", "Kitchenware"),
    ("belongings_other", "Other belongings"),
];

/// Whether a category is a belongings category.
pub fn is_belonging(category: Option<&str>) -> bool {
    category.is_some_and(|c| BELONGINGS.iter().any(|(id, _)| *id == c))
}

/// The label for a belongings category.
pub fn belonging_label(category: &str) -> Option<&'static str> {
    BELONGINGS
        .iter()
        .find(|(id, _)| *id == category)
        .map(|(_, l)| *l)
}

/// What [`insured`] gives when the household has not chosen.
pub fn insured_by_default(i: &Item) -> bool {
    i.price.is_some() || i.value.is_some() || is_belonging(i.category.as_deref())
}

/// Whether a thing is in the insurance inventory: the household's choice,
/// or the default.
pub fn insured(i: &Item) -> bool {
    i.insure.unwrap_or_else(|| insured_by_default(i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ItemId, PropertyId};
    use crate::model::Money;

    fn item(category: Option<&str>) -> Item {
        Item {
            id: ItemId::new(),
            property: PropertyId::new(),
            room: None,
            parent: None,
            name: "x".into(),
            category: category.map(Into::into),
            make: None,
            model: None,
            serial: None,
            purchased: None,
            installed: None,
            warranty: None,
            location_note: None,
            template: None,
            extra_fields: vec![],
            custom: Default::default(),
            sensitivity: Default::default(),
            price: None,
            value: None,
            family: None,
            insure: None,
        }
    }

    #[test]
    fn defaults() {
        // The roof: no value, a template category: not listed.
        assert!(!insured(&item(Some("structure"))));
        assert!(!insured(&item(None)));
        // A belonging: listed, even without a value yet.
        assert!(insured(&item(Some("jewellery"))));
        // Anything with a value or a price: listed.
        let mut furnace = item(Some("heating_cooling"));
        furnace.value = Some(Money {
            minor: 300_000,
            currency: "USD".into(),
        });
        assert!(insured(&furnace));
        let mut tv = item(None);
        tv.price = Some(Money {
            minor: 99_900,
            currency: "USD".into(),
        });
        assert!(insured(&tv));
        // The household's choice wins either way.
        furnace.insure = Some(false);
        assert!(!insured(&furnace));
        let mut roof = item(Some("structure"));
        roof.insure = Some(true);
        assert!(insured(&roof));
    }

    #[test]
    fn categories() {
        assert!(is_belonging(Some("art")));
        assert!(!is_belonging(Some("plumbing")));
        assert_eq!(
            belonging_label("bikes_sports"),
            Some("Bikes and sports gear")
        );
    }
}
