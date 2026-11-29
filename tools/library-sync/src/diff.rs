//! `library-sync diff`: what changed between two library versions, in
//! plain words, for the owner to read before signing a release (TL-1).
//!
//! The changes that matter most come first: a brand's domains (where its
//! links and manual downloads may point), phone numbers, the shared
//! domains, and new brands. Then families, model patterns, links, and the
//! manufacturer's task advice (steps and intervals).

use std::collections::{BTreeMap, BTreeSet};

use housewright_core::appliances::{Family, Library, TaskOverride};

fn list(v: &[String]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.join(", ")
    }
}

fn added_removed<'a>(
    old: impl IntoIterator<Item = &'a String>,
    new: impl IntoIterator<Item = &'a String>,
) -> (Vec<String>, Vec<String>) {
    let old: BTreeSet<&String> = old.into_iter().collect();
    let new: BTreeSet<&String> = new.into_iter().collect();
    (
        new.difference(&old).map(|s| s.to_string()).collect(),
        old.difference(&new).map(|s| s.to_string()).collect(),
    )
}

fn phone(p: &Option<String>) -> &str {
    p.as_deref().unwrap_or("no phone number")
}

/// Every difference, as sections of plain lines. `shipped` is the library
/// the app ships with (`library/`), to say which changes the app will
/// refuse in an update.
pub fn diff(old: &Library, new: &Library, shipped: Option<&Library>) -> Vec<String> {
    let mut out = vec![format!(
        "Library {} -> {}",
        old.meta.version, new.meta.version
    )];

    let mut attention = Vec::new();
    let (add, rem) = added_removed(&old.shared_domains, &new.shared_domains);
    for d in add {
        attention.push(format!(
            "Shared domain added: {d} (every brand's links may point there)"
        ));
    }
    for d in rem {
        attention.push(format!("Shared domain removed: {d}"));
    }
    for (id, b) in &new.brands {
        match old.brands.get(id) {
            None => attention.push(format!(
                "New brand: {} (domains: {}; {}; also known as: {})",
                b.name,
                list(&b.domains),
                phone(&b.phone),
                list(&b.aliases)
            )),
            Some(o) => {
                let (add, rem) = added_removed(&o.domains, &b.domains);
                for d in add {
                    attention.push(format!(
                        "{}: new domain {d} (its links and manual downloads may now point there)",
                        b.name
                    ));
                }
                for d in rem {
                    attention.push(format!("{}: domain {d} removed", b.name));
                }
                if o.phone != b.phone {
                    attention.push(format!(
                        "{}: phone number changed from {} to {}",
                        b.name,
                        phone(&o.phone),
                        phone(&b.phone)
                    ));
                }
                if o.name != b.name || o.aliases != b.aliases {
                    attention.push(format!(
                        "{}: names changed from {} ({}) to {} ({})",
                        b.name,
                        o.name,
                        list(&o.aliases),
                        b.name,
                        list(&b.aliases)
                    ));
                }
                for (what, a, c) in [
                    ("website", Some(&o.website), Some(&b.website)),
                    ("support page", Some(&o.support_url), Some(&b.support_url)),
                    (
                        "manual search page",
                        o.manual_search_url.as_ref(),
                        b.manual_search_url.as_ref(),
                    ),
                ] {
                    if a != c {
                        attention.push(format!(
                            "{}: {what} changed from {} to {}",
                            b.name,
                            a.map_or("none", |s| s.as_str()),
                            c.map_or("none", |s| s.as_str())
                        ));
                    }
                }
            }
        }
    }
    for (id, b) in &old.brands {
        if !new.brands.contains_key(id) {
            attention.push(format!("Brand removed: {}", b.name));
        }
    }
    section(
        &mut out,
        "Domains, phone numbers and brands (read these first)",
        attention,
    );

    if let Some(shipped) = shipped {
        let refused = shipped.app_release_changes(new);
        let title = format!(
            "Changes the app (shipped with library {}) will refuse in an update; they need an app release",
            shipped.meta.version
        );
        section(&mut out, &title, refused);
    }

    let mut families = Vec::new();
    for (id, f) in &new.families {
        if !old.families.contains_key(id) {
            families.push(format!(
                "New family: {} ({} patterns: {})",
                f.name,
                f.model_patterns.len() + f.unconfirmed_patterns.len(),
                list(&all_patterns(f))
            ));
        }
    }
    for (id, f) in &old.families {
        if !new.families.contains_key(id) {
            families.push(format!("Family removed: {}", f.name));
        }
    }
    section(&mut out, "Families", families);

    let mut patterns = Vec::new();
    let mut links = Vec::new();
    let mut tasks = Vec::new();
    let mut facts = Vec::new();
    for (id, f) in &new.families {
        let Some(o) = old.families.get(id) else {
            continue;
        };
        let (add, rem) = added_removed(&all_patterns(o), &all_patterns(f));
        if !add.is_empty() || !rem.is_empty() {
            patterns.push(format!(
                "{}: patterns added: {}; removed: {}",
                f.name,
                list(&add),
                list(&rem)
            ));
        }
        let urls = |x: &Family| {
            x.urls()
                .into_iter()
                .map(|(_, u)| u.to_string())
                .collect::<Vec<_>>()
        };
        let (add, rem) = added_removed(&urls(o), &urls(f));
        for u in add {
            links.push(format!("{}: new link {u}", f.name));
        }
        for u in rem {
            links.push(format!("{}: link removed {u}", f.name));
        }
        tasks.extend(task_changes(&f.name, &o.tasks, &f.tasks));
        let texts = |x: &Family| x.facts.iter().map(|t| t.text.clone()).collect::<Vec<_>>();
        let (add, rem) = added_removed(&texts(o), &texts(f));
        for t in add {
            facts.push(format!("{}: new or changed fact: \"{t}\"", f.name));
        }
        if !rem.is_empty() {
            facts.push(format!(
                "{}: {} fact(s) removed or reworded",
                f.name,
                rem.len()
            ));
        }
    }
    section(&mut out, "Model patterns", patterns);
    section(&mut out, "Links added or removed", links);
    section(
        &mut out,
        "Manufacturer's task advice (steps and intervals)",
        tasks,
    );
    section(&mut out, "Facts", facts);
    out
}

fn all_patterns(f: &Family) -> Vec<String> {
    let mut v = f.model_patterns.clone();
    v.extend(
        f.unconfirmed_patterns
            .iter()
            .map(|p| format!("{p} (unconfirmed)")),
    );
    v
}

fn task_changes(family: &str, old: &[TaskOverride], new: &[TaskOverride]) -> Vec<String> {
    let old: BTreeMap<&str, &TaskOverride> = old.iter().map(|t| (t.key.as_str(), t)).collect();
    let new: BTreeMap<&str, &TaskOverride> = new.iter().map(|t| (t.key.as_str(), t)).collect();
    let mut out = Vec::new();
    let every = |t: &TaskOverride| {
        t.schedule
            .as_ref()
            .map_or("the usual interval".to_string(), |s| s.describe())
    };
    for (k, t) in &new {
        let Some(o) = old.get(k) else {
            out.push(format!("{family}, task '{k}': new advice ({})", every(t)));
            continue;
        };
        if o.schedule != t.schedule {
            out.push(format!(
                "{family}, task '{k}': interval changed from {} to {}",
                every(o),
                every(t)
            ));
        }
        if o.steps != t.steps {
            out.push(format!(
                "{family}, task '{k}': steps changed to: {}",
                t.steps
                    .as_ref()
                    .map_or("the usual steps".to_string(), |s| s.join(" / "))
            ));
        }
        if o.title != t.title || o.why != t.why || o.priority != t.priority {
            out.push(format!(
                "{family}, task '{k}': title, reason or priority changed"
            ));
        }
    }
    for k in old.keys() {
        if !new.contains_key(k) {
            out.push(format!("{family}, task '{k}': advice removed"));
        }
    }
    out
}

fn section(out: &mut Vec<String>, title: &str, lines: Vec<String>) {
    out.push(String::new());
    out.push(format!("{title}:"));
    if lines.is_empty() {
        out.push("  (no changes)".into());
    }
    out.extend(lines.into_iter().map(|l| format!("  - {l}")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use housewright_core::appliances::Bundle;

    fn shipped() -> (Bundle, housewright_core::template::Library) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (mut files, _) = crate::read_tree(&root.join("library")).unwrap();
        files.insert(
            "SNAPSHOT.toml".into(),
            std::fs::read_to_string(root.join("library/SNAPSHOT.toml")).unwrap(),
        );
        let t = housewright_core::template::Library::load_dir(root.join("templates")).unwrap();
        (Bundle::new(files), t)
    }

    fn edit(b: &Bundle, path: &str, from: &str, to: &str) -> Bundle {
        let mut b = b.clone();
        let t = b.files[path].clone();
        assert!(t.contains(from), "{path}: {from}");
        b.files.insert(path.into(), t.replacen(from, to, 1));
        b
    }

    #[test]
    fn the_same_library_has_no_changes() {
        let (b, t) = shipped();
        let l = Library::load(&b, &t, false).unwrap();
        let d = diff(&l, &l, Some(&l));
        assert_eq!(
            d.iter().filter(|x| *x == "  (no changes)").count(),
            7,
            "{d:#?}"
        );
    }

    #[test]
    fn domains_phones_patterns_links_and_steps_are_listed() {
        let (b, t) = shipped();
        let old = Library::load(&b, &t, false).unwrap();
        let fam = "families/rheem/endeavor-central-ac.toml";
        let b2 = edit(
            &b,
            "brands/rheem.toml",
            "domains = [\"",
            "domains = [\"rheem-manuals.com\", \"",
        );
        let b2 = edit(&b2, "brands/rheem.toml", "800-432-8373", "900-555-0199");
        let b2 = edit(&b2, fam, "\"RA##@@*\"", "\"RA##@@*\", \"RP##@@*\"");
        let b2 = edit(
            &b2,
            fam,
            "[[manuals]]",
            "[[manuals]]\nkind = \"product-page\"\ntitle = \"New page\"\nurl = \"https://www.rheem.com/new-page/\"\n\n[[manuals]]",
        );
        let b2 = edit(
            &b2,
            "reference/domains.toml",
            "shared = [\"",
            "shared = [\"recall-notices.org\", \"",
        );
        // A task's steps, wherever the first override with steps is.
        let (k, _) = b2
            .files
            .iter()
            .find(|(k, v)| k.starts_with("families/") && v.contains("steps = ["))
            .unwrap();
        let k = k.clone();
        let b2 = edit(
            &b2,
            &k,
            "steps = [",
            "steps = [\"A brand new first step.\", ",
        );
        let new = Library::load(&b2, &t, false).unwrap();
        let text = diff(&old, &new, Some(&old)).join("\n");
        for want in [
            "Rheem: new domain rheem-manuals.com",
            "Rheem: phone number changed from 800-432-8373 to 900-555-0199",
            "Shared domain added: recall-notices.org",
            "patterns added: RP##@@*",
            "new link https://www.rheem.com/new-page/",
            "steps changed to: A brand new first step.",
            "will refuse in an update",
            "adds the domain 'rheem-manuals.com' to Rheem",
        ] {
            assert!(text.contains(want), "missing '{want}' in:\n{text}");
        }
    }

    #[test]
    fn new_brands_and_families_are_listed() {
        let (b, t) = shipped();
        let old = Library::load(&b, &t, false).unwrap();
        let mut b2 = b.clone();
        b2.files.insert(
            "brands/acme-heat.toml".into(),
            "format = 1\nid = \"acme-heat\"\nname = \"Acme Heat\"\ndomains = [\"acmeheat.com\"]\nwebsite = \"https://www.acmeheat.com/\"\nsupport_url = \"https://www.acmeheat.com/support/\"\n".into(),
        );
        let fam = "families/rheem/endeavor-central-ac.toml";
        b2.files.insert(
            "families/rheem/endeavor-2027.toml".into(),
            b.files[fam]
                .replace("id = \"endeavor-central-ac\"", "id = \"endeavor-2027\"")
                .replace(
                    "Rheem Endeavor Line air conditioners",
                    "Rheem Endeavor 2027",
                ),
        );
        b2.files.remove("families/rheem/preferred-softeners.toml");
        let new = Library::load(&b2, &t, false).unwrap();
        let text = diff(&old, &new, None).join("\n");
        for want in [
            "New brand: Acme Heat (domains: acmeheat.com; no phone number",
            "New family: Rheem Endeavor 2027",
            "Family removed:",
        ] {
            assert!(text.contains(want), "missing '{want}' in:\n{text}");
        }
        assert!(!text.contains("will refuse"));
    }
}
