//! The appliance library (D-127 to D-129): brands, model families, links to
//! the manufacturers' official manual pages, and maintenance facts in our
//! own words, from the public repository `holdTheDoorHoid/housewright-library`
//! (CC BY 4.0). The app ships a pinned snapshot of it (`library/`) and may
//! download a newer published version (see [`bundle`]).
//!
//! Pure: text in, values out. Matching a make and model to a family is in
//! [`matching`]; it only ever suggests, and the person confirms.

pub mod bundle;
pub mod check;
pub mod matching;
pub mod model;

use std::collections::BTreeMap;

use crate::template::Library as Templates;

pub use bundle::{Bundle, Manifest};
pub use check::Problems;
pub use model::*;

/// A loaded, checked library.
#[derive(Clone, Debug)]
pub struct Library {
    pub meta: SnapshotMeta,
    pub shared_domains: Vec<String>,
    pub categories: BTreeMap<String, Category>,
    pub brands: BTreeMap<String, Brand>,
    /// Keyed by the full id, `<brand>/<family>`.
    pub families: BTreeMap<String, Family>,
    /// Files that failed a check and were left out (shipped snapshot only;
    /// a downloaded update with any problem is refused whole).
    pub skipped: Vec<String>,
    /// Every problem found (shipped snapshot only), one line each.
    pub problems: Vec<String>,
}

/// Uppercase letters and digits only: how brand names are compared
/// ("A. O. Smith" and "AO SMITH" are both `AOSMITH`).
pub fn normalise_brand(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// A model number or pattern without case, spaces, hyphens, slashes, dots
/// or underscores (the library's FORMAT.md).
pub fn normalise_model(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '/' | '.' | '_'))
        .flat_map(|c| c.to_uppercase())
        .collect()
}

/// The most `*` a model pattern may have. Every pattern in the library
/// has at most one; each `*` multiplies the work of matching (CO-3).
pub const MAX_PATTERN_STARS: usize = 3;
/// The longest a model pattern may be, after normalising. The library's
/// longest is 14 characters; the matcher also ignores models longer than
/// this.
pub const MAX_PATTERN_CHARS: usize = 40;

/// Why a model pattern is unusable, if it is.
pub fn pattern_problem(p: &str) -> Option<String> {
    let n = normalise_model(p);
    if n.is_empty() {
        return Some("is empty".into());
    }
    if n.chars().count() > MAX_PATTERN_CHARS {
        return Some(format!("is longer than {MAX_PATTERN_CHARS} characters"));
    }
    if n.matches('*').count() > MAX_PATTERN_STARS {
        return Some(format!("has more than {MAX_PATTERN_STARS} '*'"));
    }
    if let Some(c) = n
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '#' | '@' | '?' | '*')))
    {
        return Some(format!("contains '{c}'"));
    }
    if n.chars().take_while(char::is_ascii_alphanumeric).count() < 2 {
        return Some("must start with at least two literal letters or digits".into());
    }
    None
}

impl Library {
    /// Load a bundle. `strict`: any problem refuses the whole bundle (for
    /// downloaded updates). Otherwise files with problems are left out and
    /// listed in [`Library::skipped`] (the shipped snapshot, which a test
    /// keeps free of problems).
    pub fn load(b: &Bundle, templates: &Templates, strict: bool) -> Result<Self, String> {
        let mut problems = Problems::default();
        let mut skipped = Vec::new();
        let meta: SnapshotMeta = parse(b, "SNAPSHOT.toml")?;
        if meta.format != 1 {
            return Err(format!(
                "library snapshot format {} is not supported",
                meta.format
            ));
        }
        if bundle::parse_version(&meta.version).is_none() {
            return Err(format!("'{}' is not a library version", meta.version));
        }
        let domains: Domains = parse(b, "reference/domains.toml")?;
        // A shared domain that is not a public name (SH-7) is a problem,
        // and is never used.
        let mut shared = Vec::new();
        for d in domains.shared {
            match check::domain_problem(&d) {
                Some(why) => problems
                    .0
                    .push(format!("reference/domains.toml: shared domain '{d}' {why}")),
                None => shared.push(d),
            }
        }

        let mut categories = BTreeMap::new();
        let mut brands = BTreeMap::new();
        let mut families = BTreeMap::new();
        for (path, text) in &b.files {
            let parts: Vec<&str> = path.split('/').collect();
            let stem = |f: &str| f.trim_end_matches(".toml").to_string();
            match parts.as_slice() {
                ["categories", f] => match toml::from_str::<Category>(text) {
                    Ok(c) if c.id == stem(f) => {
                        categories.insert(c.id.clone(), c);
                    }
                    Ok(_) => problems
                        .0
                        .push(format!("{path}: id must equal the file name")),
                    Err(e) => problems.0.push(format!("{path}: {}", e.message())),
                },
                ["brands", f] => match toml::from_str::<Brand>(text) {
                    Ok(x) if x.id == stem(f) => {
                        brands.insert(x.id.clone(), x);
                    }
                    Ok(_) => problems
                        .0
                        .push(format!("{path}: id must equal the file name")),
                    Err(e) => problems.0.push(format!("{path}: {}", e.message())),
                },
                ["families", bdir, f] => match toml::from_str::<Family>(text) {
                    Ok(x) if x.id == stem(f) && x.brand == *bdir => {
                        families.insert(format!("{bdir}/{}", x.id), x);
                    }
                    Ok(_) => problems.0.push(format!(
                        "{path}: id and brand must equal the file and folder names"
                    )),
                    Err(e) => problems.0.push(format!("{path}: {}", e.message())),
                },
                _ => {}
            }
        }

        for (id, c) in &categories {
            let mut p = Problems::default();
            check::check_category(&mut p, &format!("categories/{id}.toml"), c, templates);
            problems.0.extend(p.0);
        }
        let mut bad_brands = Vec::new();
        for (id, x) in &brands {
            let mut p = Problems::default();
            check::check_brand(&mut p, &format!("brands/{id}.toml"), x, &shared);
            if !p.is_empty() {
                bad_brands.push(id.clone());
                problems.0.extend(p.0);
            }
        }
        for id in &bad_brands {
            brands.remove(id);
            skipped.push(format!("brands/{id}.toml"));
        }
        let mut bad_families = Vec::new();
        for (id, f) in &families {
            let file = format!("families/{id}.toml");
            let mut p = Problems::default();
            match (brands.get(&f.brand), categories.get(&f.category)) {
                (Some(brand), Some(cat)) => {
                    // A family may have no template yet (thermostats,
                    // ranges): it still has links and facts.
                    check::check_family(&mut p, &file, f, brand, cat, &shared, templates);
                }
                (None, _) => p.0.push(format!("{file}: brand '{}' is missing", f.brand)),
                (_, None) => {
                    p.0.push(format!("{file}: category '{}' is missing", f.category))
                }
            }
            if !p.is_empty() {
                bad_families.push(id.clone());
                problems.0.extend(p.0);
            }
        }
        for id in &bad_families {
            families.remove(id);
            skipped.push(format!("families/{id}.toml"));
        }
        if strict && !problems.is_empty() {
            let n = problems.0.len();
            let first = problems
                .0
                .into_iter()
                .take(3)
                .collect::<Vec<_>>()
                .join("; ");
            return Err(format!("{n} problems in the library ({first})"));
        }
        Ok(Self {
            problems: problems.0,
            meta,
            shared_domains: shared,
            categories,
            brands,
            families,
            skipped,
        })
    }

    /// The generic template a family builds on.
    pub fn template_of(&self, f: &Family) -> Option<String> {
        f.extends.clone().or_else(|| {
            self.categories
                .get(&f.category)
                .and_then(|c| c.template.clone())
        })
    }

    /// Whether the family belongs to a life-safety category (alarms, gas).
    pub fn life_safety(&self, f: &Family) -> bool {
        self.categories
            .get(&f.category)
            .is_some_and(|c| c.life_safety)
    }

    pub fn family(&self, id: &str) -> Option<&Family> {
        self.families.get(id)
    }

    /// What a library update changes that only an app release may change
    /// (TL-1), with `self` the library shipped inside the app. Empty when
    /// the update may be used.
    ///
    /// The release signature proves the owner published an update; this
    /// is the defence that survives a stolen signing key. For every brand
    /// the app shipped with, an update may not:
    /// - add a domain to the brand (its links, and the "Save the official
    ///   manual" download, may only go to the brand's own domains, so a new
    ///   domain is where a forged link would point); removing one is fine;
    /// - change or add the brand's support phone number (removing it is
    ///   fine);
    /// - add a shared domain (any brand's links may use those);
    /// - add a *new* brand answering to a shipped brand's name or one of its
    ///   aliases (it would be suggested for that brand's things, with links
    ///   on domains of its own).
    ///
    /// Everything else may change in an update: new families and links on
    /// the brands' existing domains, facts, steps, intervals, patterns, and
    /// new brands with their own names and domains. A change listed here
    /// waits for an app release, where the owner reviews the shipped data.
    pub fn app_release_changes(&self, update: &Library) -> Vec<String> {
        let mut out = Vec::new();
        for d in &update.shared_domains {
            if !self.shared_domains.contains(d) {
                out.push(format!(
                    "it adds the shared domain '{d}', which only an app update may add"
                ));
            }
        }
        let mut shipped_names: BTreeMap<String, &str> = BTreeMap::new();
        for b in self.brands.values() {
            for n in std::iter::once(&b.name).chain(&b.aliases) {
                shipped_names.insert(normalise_brand(n), &b.name);
            }
        }
        for (id, new) in &update.brands {
            match self.brands.get(id) {
                Some(old) => {
                    for d in &new.domains {
                        if !old.domains.contains(d) {
                            out.push(format!(
                                "it adds the domain '{d}' to {}, which only an app update may add",
                                old.name
                            ));
                        }
                    }
                    if new.phone.is_some() && new.phone != old.phone {
                        out.push(format!(
                            "it changes {}'s phone number, which only an app update may change",
                            old.name
                        ));
                    }
                }
                None => {
                    for n in std::iter::once(&new.name).chain(&new.aliases) {
                        if let Some(owner) = shipped_names.get(&normalise_brand(n)) {
                            out.push(format!(
                                "its new brand '{id}' answers to '{n}', a name of {owner}; only an app update may add that"
                            ));
                        }
                    }
                }
            }
        }
        out
    }

    /// The domains a family's links may be on: its brand's own (manual
    /// downloads use only these, never the shared government domains).
    pub fn brand_domains(&self, f: &Family) -> Vec<String> {
        self.brands
            .get(&f.brand)
            .map(|b| b.domains.clone())
            .unwrap_or_default()
    }
}

fn parse<T: serde::de::DeserializeOwned>(b: &Bundle, path: &str) -> Result<T, String> {
    let text = b
        .files
        .get(path)
        .ok_or_else(|| format!("the library has no {path}"))?;
    toml::from_str(text).map_err(|e| format!("{path}: {}", e.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped library, read from `library/` with `templates/`.
    fn real() -> (Bundle, Templates) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        fn walk(base: &std::path::Path, dir: &std::path::Path, out: &mut BTreeMap<String, String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else if p.extension().is_some_and(|x| x == "toml") {
                    let rel = p
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(rel, std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let lib = root.join("library");
        let mut files = BTreeMap::new();
        walk(&lib, &lib, &mut files);
        let templates = Templates::load_dir(root.join("templates")).unwrap();
        (Bundle::new(files), templates)
    }

    fn changes(edit: impl Fn(&mut BTreeMap<String, String>)) -> Vec<String> {
        let (b, t) = real();
        let shipped = Library::load(&b, &t, false).unwrap();
        let mut u = b.clone();
        edit(&mut u.files);
        let update = Library::load(&u, &t, true).unwrap_or_else(|e| panic!("{e}"));
        shipped.app_release_changes(&update)
    }

    fn replace(files: &mut BTreeMap<String, String>, path: &str, from: &str, to: &str) {
        let t = files[path].clone();
        assert!(t.contains(from), "{path} has no {from}");
        files.insert(path.into(), t.replacen(from, to, 1));
    }

    const NEW_BRAND: &str = r#"format = 1
id = "acme-heat"
name = "Acme Heat"
aliases = ["ACME HEAT"]
domains = ["acmeheat.com"]
website = "https://www.acmeheat.com/"
support_url = "https://www.acmeheat.com/support/"
phone = "800-555-0100"
"#;

    /// TL-1: what a normal update does passes: a new family of an existing
    /// brand with links on its existing domains, new facts, new steps and
    /// intervals, new patterns, a domain or phone removed, and a new brand
    /// with domains of its own.
    #[test]
    fn tl1_a_normal_update_needs_no_app_release() {
        let (b, t) = real();
        let shipped = Library::load(&b, &t, false).unwrap();
        assert!(shipped.app_release_changes(&shipped).is_empty());
        let c = changes(|f| {
            let fam = "families/rheem/endeavor-central-ac.toml";
            let copy = f[fam]
                .replace(
                    "id = \"endeavor-central-ac\"",
                    "id = \"endeavor-central-ac-2027\"",
                )
                .replace("\"RA##@@*\", \"WA##@@*\"", "\"RB##@@*\"");
            f.insert("families/rheem/endeavor-central-ac-2027.toml".into(), copy);
            replace(
                f,
                fam,
                "[[facts]]",
                "[[facts]]\ntopic = \"model\"\ntext = \"A new fact in our own words.\"\nsource = \"https://www.rheem.com/products/residential/heating-and-cooling/air-conditioners/\"\n\n[[facts]]",
            );
            replace(f, fam, "\"RA##@@*\"", "\"RA##@@*\", \"RP##@@*\"");
            replace(f, "brands/rheem.toml", ", \"rheemwatertreatment.com\"", "");
            // Its links were on the removed domain (a real update would
            // move or drop them too).
            f.remove("families/rheem/preferred-softeners.toml");
            replace(f, "brands/rheem.toml", "phone = \"800-432-8373\"\n", "");
            f.insert("brands/acme-heat.toml".into(), NEW_BRAND.into());
        });
        assert!(c.is_empty(), "{c:?}");
    }

    /// One change an update tries to make to the library's files.
    type Change = Box<dyn Fn(&mut BTreeMap<String, String>)>;

    #[test]
    fn tl1_brand_domains_phones_and_names_wait_for_an_app_release() {
        let cases: Vec<(&str, Change)> = vec![
            (
                "adds the domain 'rheem-manuals.com' to Rheem",
                Box::new(|f| {
                    replace(
                        f,
                        "brands/rheem.toml",
                        "domains = [\"",
                        "domains = [\"rheem-manuals.com\", \"",
                    )
                }),
            ),
            (
                "changes Rheem's phone number",
                Box::new(|f| replace(f, "brands/rheem.toml", "800-432-8373", "900-555-0199")),
            ),
            (
                "adds the shared domain 'evil-gov.org'",
                Box::new(|f| {
                    replace(
                        f,
                        "reference/domains.toml",
                        "shared = [\"",
                        "shared = [\"evil-gov.org\", \"",
                    )
                }),
            ),
            (
                "answers to 'Rheem', a name of Rheem",
                Box::new(|f| {
                    f.insert(
                        "brands/acme-heat.toml".into(),
                        NEW_BRAND
                            .replace("[\"ACME HEAT\"]", "[\"R.H.E.E.M.\"]")
                            .replace("name = \"Acme Heat\"", "name = \"Rheem\""),
                    );
                }),
            ),
        ];
        for (want, edit) in cases {
            let c = changes(edit);
            assert!(c.iter().any(|x| x.contains(want)), "{want}: {c:?}");
        }
        // A brand that had no phone may not gain one either.
        let (b, t) = real();
        let shipped = Library::load(&b, &t, false).unwrap();
        let (id, _) = shipped
            .brands
            .iter()
            .find(|(_, x)| x.phone.is_none())
            .expect("a brand with no phone");
        let path = format!("brands/{id}.toml");
        let c = changes(|f| {
            let t = f[&path].clone();
            let at = t.find("\nwebsite").unwrap();
            f.insert(
                path.clone(),
                format!("{}\nphone = \"800-555-0123\"{}", &t[..at], &t[at..]),
            );
        });
        assert!(c.iter().any(|x| x.contains("phone number")), "{c:?}");
    }
}
