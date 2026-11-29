//! Which model family a make and model look like. Conservative by design
//! (P2, D-29): it only suggests, always says why, and the person confirms.
//!
//! 1. **Brand.** The make, as uppercase letters and digits, must equal a
//!    brand's name or one of its label spellings (`aliases`); a make that
//!    merely *starts* with a spelling of four or more characters ("Whirlpool
//!    Corp") counts, but only as a possible match. No make, no match: a
//!    model number alone is never enough.
//! 2. **Model.** The model number is tested against the model patterns of
//!    that brand's families (`#` digit, `@` letter, `?` either, `*` any run),
//!    narrowed to the kind of thing when it is known. A read label often
//!    confuses 0 and O, 1 and I, 5 and S, 8 and B, 2 and Z: up to two such
//!    swaps are tried, and a match that needed one is only "possible", with
//!    the corrected reading shown.
//! 3. **Ranking.** The pattern with the most fixed characters wins ("RA16AY*"
//!    over "RA##@@*"). A match is *strong* only when the brand is exact, no
//!    swap was needed, the family's patterns are confirmed, and no other
//!    family fits as well. Anything else is shown as possible, and when the
//!    brand matches but no pattern does, the brand's families are offered by
//!    name, with "none of these".

use serde::Serialize;

use super::{Library, normalise_brand, normalise_model};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Brand exact, model fits one family's confirmed pattern.
    Model,
    /// Fits, with a caveat (a read character swapped, a tie, an unconfirmed
    /// pattern, a loose brand match).
    Possible,
    /// Same brand; the model number did not fit any pattern.
    Brand,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FamilyMatch {
    /// `<brand>/<family>`.
    pub family: String,
    pub confidence: Confidence,
    /// Plain sentences: why it matched.
    pub reasons: Vec<String>,
    /// The pattern that fitted.
    pub pattern: Option<String>,
    /// When characters were swapped to fit: the model as it then reads.
    pub corrected_model: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MatchResult {
    /// Brand ids whose name or label spelling matched the make.
    pub brands: Vec<String>,
    /// Best first. Empty when nothing fits.
    pub families: Vec<FamilyMatch>,
}

/// Models shorter than this are not matched against patterns.
const MIN_MODEL: usize = 4;
/// At most this many swapped characters.
const MAX_SWAPS: usize = 2;
/// Up to this many suggestions.
const MAX_RESULTS: usize = 5;
/// Up to this many of a brand's families when no pattern fits.
const MAX_BRAND_LIST: usize = 12;

/// Letters a camera reads for a digit, and the digit they stand for.
fn as_digit(c: char) -> Option<char> {
    match c {
        'O' | 'Q' | 'D' => Some('0'),
        'I' | 'L' => Some('1'),
        'Z' => Some('2'),
        'S' => Some('5'),
        'B' => Some('8'),
        _ => None,
    }
}

/// Digits a camera reads for a letter, and the letter they stand for.
fn as_letter(c: char) -> Option<char> {
    match c {
        '0' => Some('O'),
        '1' => Some('I'),
        '2' => Some('Z'),
        '5' => Some('S'),
        '8' => Some('B'),
        _ => None,
    }
}

/// Could `m` (as read) be the literal `p`?
fn swap_for(p: char, m: char) -> Option<char> {
    if p.is_ascii_digit() {
        as_digit(m).filter(|d| *d == p)
    } else {
        as_letter(m).filter(|l| *l == p)
    }
}

/// Models longer than this are never matched (no real model number is;
/// the same limit as a pattern's, [`super::MAX_PATTERN_CHARS`]).
const MAX_MODEL: usize = super::MAX_PATTERN_CHARS;

/// What one step of [`fit`] chose: how many model characters a `*` took, or
/// the character a literal was read as.
#[derive(Clone, Copy)]
enum Step {
    Star(usize),
    Char(char),
}

/// Whole-string match of a normalised model against a normalised pattern,
/// allowing up to `budget` swapped characters. Returns the fewest swaps and
/// the model as read with them.
///
/// Bounded (CO-3): a run of `*` counts as one, models longer than
/// [`MAX_MODEL`] never match, and each (place in the pattern, place in the
/// model, swaps left) is worked out once and remembered, so the work grows
/// with pattern length x model length, never exponentially with the
/// number of `*`. The answer is the one the plain recursive search gives.
fn fit(p: &[char], m: &[char], budget: usize) -> Option<(usize, Vec<char>)> {
    if m.len() > MAX_MODEL {
        return None;
    }
    let mut p = p.to_vec();
    p.dedup_by(|a, b| *a == '*' && *b == '*');
    let mut memo = Memo {
        p: &p,
        m,
        seen: std::collections::HashMap::new(),
    };
    let cost = memo.best(0, 0, budget)?;
    // Walk the remembered choices to rebuild the reading.
    let (mut pi, mut mi, mut left) = (0, 0, budget);
    let mut out = Vec::with_capacity(m.len());
    while pi < p.len() {
        match memo.seen[&(pi, mi, left)] {
            Some((_, Step::Star(n))) => {
                out.extend_from_slice(&m[mi..mi + n]);
                mi += n;
            }
            Some((_, Step::Char(c))) => {
                // A swapped character used one of the budget.
                left -= read_as(p[pi], m[mi]).map_or(0, |(cost, _)| cost);
                out.push(c);
                mi += 1;
            }
            None => unreachable!("a remembered fit leads only to fits"),
        }
        pi += 1;
    }
    Some((cost, out))
}

/// The cost (0 or 1) of reading model character `mc` for pattern character
/// `pc`, and the character it is read as; `None` when it cannot be.
fn read_as(pc: char, mc: char) -> Option<(usize, char)> {
    Some(match pc {
        '#' if mc.is_ascii_digit() => (0, mc),
        '#' => (1, as_digit(mc)?),
        '@' if mc.is_ascii_alphabetic() => (0, mc),
        '@' => (1, as_letter(mc)?),
        '?' if mc.is_ascii_alphanumeric() => (0, mc),
        _ if pc == mc => (0, mc),
        _ => (1, swap_for(pc, mc)?),
    })
}

/// The remembered search behind [`fit`].
struct Memo<'a> {
    p: &'a [char],
    m: &'a [char],
    /// (pattern place, model place, swaps left) -> fewest swaps and the
    /// choice that gives them, or `None` when nothing fits from there.
    seen: std::collections::HashMap<(usize, usize, usize), Option<(usize, Step)>>,
}

impl Memo<'_> {
    fn best(&mut self, pi: usize, mi: usize, budget: usize) -> Option<usize> {
        if let Some(r) = self.seen.get(&(pi, mi, budget)) {
            return r.map(|(c, _)| c);
        }
        let r = self.work(pi, mi, budget);
        self.seen.insert((pi, mi, budget), r);
        r.map(|(c, _)| c)
    }

    fn work(&mut self, pi: usize, mi: usize, budget: usize) -> Option<(usize, Step)> {
        let (p, m) = (self.p, self.m);
        let Some(&pc) = p.get(pi) else {
            return (mi == m.len()).then_some((0, Step::Star(0)));
        };
        if pc == '*' {
            let mut best: Option<(usize, Step)> = None;
            for i in 0..=m.len() - mi {
                if !m[mi..mi + i].iter().all(char::is_ascii_alphanumeric) {
                    break;
                }
                if let Some(cost) = self.best(pi + 1, mi + i, budget)
                    && best.is_none_or(|(b, _)| cost < b)
                {
                    best = Some((cost, Step::Star(i)));
                    if cost == 0 {
                        break;
                    }
                }
            }
            return best;
        }
        let &mc = m.get(mi)?;
        let (cost, used) = read_as(pc, mc)?;
        if cost > budget {
            return None;
        }
        let rest = self.best(pi + 1, mi + 1, budget - cost)?;
        Some((cost + rest, Step::Char(used)))
    }
}

/// Exact whole-string match (no swaps), as the library's own checker does.
pub fn pattern_matches(pattern: &str, model: &str) -> bool {
    let p: Vec<char> = normalise_model(pattern).chars().collect();
    let m: Vec<char> = normalise_model(model).chars().collect();
    fit(&p, &m, 0).is_some()
}

/// Fixed characters in a pattern: how specific it is.
fn literals(pattern: &str) -> usize {
    normalise_model(pattern)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .count()
}

/// Brands whose name or label spelling matches the make. `true` = exact.
fn brands_for(lib: &Library, make: &str) -> Vec<(String, bool, String)> {
    let m = normalise_brand(make);
    if m.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (id, b) in &lib.brands {
        let names = std::iter::once(&b.name).chain(&b.aliases);
        let mut hit: Option<(bool, String)> = None;
        for n in names {
            let nn = normalise_brand(n);
            if nn == m {
                hit = Some((true, n.clone()));
                break;
            }
            if nn.len() >= 4 && m.starts_with(&nn) && hit.is_none() {
                hit = Some((false, n.clone()));
            }
        }
        if let Some((exact, spelled)) = hit {
            out.push((id.clone(), exact, spelled));
        }
    }
    // Exact matches only, when there are any.
    if out.iter().any(|(_, e, _)| *e) {
        out.retain(|(_, e, _)| *e);
    }
    out
}

/// Suggest families for a make and model. `template`: the kind of thing it
/// is, when known (only families extending that template are offered).
pub fn find(lib: &Library, make: &str, model: &str, template: Option<&str>) -> MatchResult {
    let brands = brands_for(lib, make);
    if brands.is_empty() {
        return MatchResult::default();
    }
    let model_n: Vec<char> = normalise_model(model).chars().collect();
    let model_ok = model_n.len() >= MIN_MODEL
        && model_n.len() <= MAX_MODEL
        && model_n.iter().all(char::is_ascii_alphanumeric);

    struct Cand {
        id: String,
        swaps: usize,
        lits: usize,
        pattern: String,
        corrected: String,
        brand_exact: bool,
        brand_text: String,
        unverified: bool,
    }
    let mut cands: Vec<Cand> = Vec::new();
    let mut brand_only: Vec<(String, bool, String)> = Vec::new();
    for (bid, exact, spelled) in &brands {
        for (fid, f) in lib.families.iter().filter(|(_, f)| &f.brand == bid) {
            if let Some(t) = template
                && lib.template_of(f).as_deref() != Some(t)
            {
                continue;
            }
            // (swaps, literals, pattern, corrected reading, from an unconfirmed pattern)
            let mut best: Option<(usize, usize, String, String, bool)> = None;
            if model_ok {
                let pats = f
                    .model_patterns
                    .iter()
                    .map(|p| (p, false))
                    .chain(f.unconfirmed_patterns.iter().map(|p| (p, true)));
                for (pat, unconfirmed) in pats {
                    let p: Vec<char> = normalise_model(pat).chars().collect();
                    if let Some((swaps, read)) = fit(&p, &model_n, MAX_SWAPS) {
                        let lits = literals(pat);
                        // Confirmed patterns win ties over unconfirmed ones.
                        let key = (swaps, unconfirmed, std::cmp::Reverse(lits));
                        let better = best
                            .as_ref()
                            .is_none_or(|(s, l, _, _, u)| key < (*s, *u, std::cmp::Reverse(*l)));
                        if better {
                            best = Some((
                                swaps,
                                lits,
                                pat.clone(),
                                read.into_iter().collect(),
                                unconfirmed,
                            ));
                        }
                    }
                }
            }
            match best {
                Some((swaps, lits, pattern, corrected, unconfirmed)) => cands.push(Cand {
                    id: fid.clone(),
                    swaps,
                    lits,
                    pattern,
                    corrected,
                    brand_exact: *exact,
                    brand_text: spelled.clone(),
                    unverified: f.unverified || unconfirmed,
                }),
                None => brand_only.push((fid.clone(), *exact, spelled.clone())),
            }
        }
    }

    let brand_reason = |exact: bool, spelled: &str, brand: &str| {
        if exact {
            format!(
                "The make “{}” is how {brand} is written on its labels.",
                make.trim()
            )
        } else {
            format!(
                "The make “{}” starts with “{spelled}”, a name {brand} uses.",
                make.trim()
            )
        }
    };
    let brand_name = |fid: &str| {
        let bid = fid.split('/').next().unwrap_or_default();
        lib.brands
            .get(bid)
            .map(|b| b.name.clone())
            .unwrap_or_default()
    };

    cands.sort_by(|a, b| {
        (a.swaps, std::cmp::Reverse(a.lits), &a.id).cmp(&(
            b.swaps,
            std::cmp::Reverse(b.lits),
            &b.id,
        ))
    });
    let mut families = Vec::new();
    let top_tied =
        cands.len() > 1 && cands[0].swaps == cands[1].swaps && cands[0].lits == cands[1].lits;
    for (i, c) in cands.iter().enumerate() {
        let mut reasons = vec![brand_reason(
            c.brand_exact,
            &c.brand_text,
            &brand_name(&c.id),
        )];
        let model_shown: String = model.trim().to_string();
        if c.swaps == 0 {
            reasons.push(format!(
                "Model {model_shown} fits this family’s model numbers ({}; # is a digit, @ a letter).",
                c.pattern
            ));
        } else {
            reasons.push(format!(
                "Model {model_shown} fits this family’s model numbers ({}) if it reads {}: labels are hard to read, and 0 and O look alike.",
                c.pattern, c.corrected
            ));
        }
        if c.unverified {
            reasons.push("The library has not confirmed this family’s model numbers.".into());
        }
        let strong = i == 0 && !top_tied && c.swaps == 0 && c.brand_exact && !c.unverified;
        if i == 0 && top_tied {
            reasons.push("More than one family fits as well; check which is yours.".into());
        } else if i > 0 {
            reasons.push("A closer match is listed first.".into());
        }
        families.push(FamilyMatch {
            family: c.id.clone(),
            confidence: if strong {
                Confidence::Model
            } else {
                Confidence::Possible
            },
            reasons,
            pattern: Some(c.pattern.clone()),
            corrected_model: (c.swaps > 0).then(|| c.corrected.clone()),
        });
    }
    if families.is_empty() {
        for (fid, exact, spelled) in &brand_only {
            let mut reasons = vec![brand_reason(*exact, spelled, &brand_name(fid))];
            reasons.push(if model_ok {
                "The library does not know this model number (many families do not list model numbers yet); pick yours by name."
                    .into()
            } else {
                "No model number to compare yet.".into()
            });
            families.push(FamilyMatch {
                family: fid.clone(),
                confidence: Confidence::Brand,
                reasons,
                pattern: None,
                corrected_model: None,
            });
        }
    }
    // Pattern matches: the best few. Brand only: the brand's families in
    // this kind, by name, so the person can pick (or say none of these).
    if families.iter().any(|f| f.confidence != Confidence::Brand) {
        families.truncate(MAX_RESULTS);
    } else {
        families.truncate(MAX_BRAND_LIST);
    }
    MatchResult {
        brands: brands.into_iter().map(|(b, _, _)| b).collect(),
        families,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        normalise_model(s).chars().collect()
    }

    #[test]
    fn exact_patterns() {
        assert!(pattern_matches("WRF5##*", "wrf555sdfz"));
        assert!(pattern_matches("XG##T##HE##U#", "XG50T12HE40U0"));
        assert!(pattern_matches("PROG##-##N RH67", "PROG50-38N RH67"));
        assert!(!pattern_matches("WRF5##", "WRF555SDFZ"));
        assert!(!pattern_matches("XG@#", "XG55"));
    }

    #[test]
    fn swaps_are_counted_and_corrected() {
        // "XG5O..." read with the letter O where a digit belongs.
        let (n, read) = fit(&chars("XG##T##HE##U#"), &chars("XG5OT12HE40U0"), 2).unwrap();
        assert_eq!(n, 1);
        assert_eq!(read.into_iter().collect::<String>(), "XG50T12HE40U0");
        // A literal letter read as a digit: "WRF" read "WRF" fine, "0" for "O".
        let (n, read) = fit(&chars("GDT6##*"), &chars("GDT6950"), 2).unwrap();
        assert_eq!(n, 0);
        assert_eq!(read.len(), 7);
        let (n, _) = fit(&chars("WD@@####"), &chars("WD0E1234"), 2).unwrap();
        assert_eq!(n, 1);
        // Too many swaps.
        assert!(fit(&chars("XG##T##"), &chars("XGOOTII"), 2).is_none());
        // Not confusable at all.
        assert!(fit(&chars("XG##"), &chars("XGAA"), 2).is_none());
    }

    /// CO-3: a pattern full of `*` against a long model that does not fit
    /// used to try every way of splitting the model between the stars
    /// (about ten times longer for each extra star). It must stay instant.
    #[test]
    fn co3_many_stars_match_in_milliseconds() {
        let pattern = format!("AB{}X", "*".repeat(20));
        let model = "AB".to_string() + &"C".repeat(38);
        assert_eq!(model.len(), 40);
        let start = std::time::Instant::now();
        assert!(fit(&chars(&pattern), &chars(&model), MAX_SWAPS).is_none());
        assert!(!pattern_matches(&pattern, &model));
        // Stars apart, so collapsing them is not what saves the day.
        let spaced = format!("AB{}X", "*C".repeat(10));
        assert!(fit(&chars(&spaced), &chars(&model), MAX_SWAPS).is_none());
        let took = start.elapsed();
        assert!(took.as_millis() < 50, "took {took:?}");
    }

    /// The matcher as it was before CO-3 (no memo, no collapsing): the
    /// reference the bounded one must agree with on every real pattern.
    fn reference_fit(p: &[char], m: &[char], budget: usize) -> Option<(usize, Vec<char>)> {
        let Some(&pc) = p.first() else {
            return m.is_empty().then(|| (0, Vec::new()));
        };
        if pc == '*' {
            let mut best: Option<(usize, Vec<char>)> = None;
            for i in 0..=m.len() {
                if !m[..i].iter().all(char::is_ascii_alphanumeric) {
                    break;
                }
                if let Some((cost, rest)) = reference_fit(&p[1..], &m[i..], budget)
                    && best.as_ref().is_none_or(|(b, _)| cost < *b)
                {
                    let mut out = m[..i].to_vec();
                    out.extend(rest);
                    best = Some((cost, out));
                    if cost == 0 {
                        break;
                    }
                }
            }
            return best;
        }
        let &mc = m.first()?;
        let (cost, used) = match pc {
            '#' if mc.is_ascii_digit() => (0, mc),
            '#' => (1, as_digit(mc)?),
            '@' if mc.is_ascii_alphabetic() => (0, mc),
            '@' => (1, as_letter(mc)?),
            '?' if mc.is_ascii_alphanumeric() => (0, mc),
            _ if pc == mc => (0, mc),
            _ => (1, swap_for(pc, mc)?),
        };
        if cost > budget {
            return None;
        }
        let (rest_cost, rest) = reference_fit(&p[1..], &m[1..], budget - cost)?;
        let mut out = vec![used];
        out.extend(rest);
        Some((cost + rest_cost, out))
    }

    /// Every pattern in the shipped library (`library/` in this
    /// repository) against every recorded model number, as read and with
    /// characters a camera confuses swapped in: the bounded matcher gives
    /// exactly the answer the old one gave, and every pattern passes the
    /// new limits.
    #[test]
    fn co3_every_real_pattern_matches_as_before() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/families");
        let mut patterns = Vec::new();
        let mut models = Vec::new();
        for brand in std::fs::read_dir(&root).unwrap() {
            for file in std::fs::read_dir(brand.unwrap().path()).unwrap() {
                let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
                let f: super::super::Family = toml::from_str(&text).unwrap();
                patterns.extend(
                    f.model_patterns
                        .iter()
                        .chain(&f.unconfirmed_patterns)
                        .cloned(),
                );
                models.extend(f.model_examples.iter().cloned());
            }
        }
        assert!(patterns.len() > 50, "{} patterns", patterns.len());
        assert!(models.len() > 100, "{} models", models.len());
        // Misread versions: every O for 0, every 0 for O, and so on.
        let misread: Vec<String> = models
            .iter()
            .flat_map(|m| {
                [('0', 'O'), ('O', '0'), ('1', 'I'), ('5', 'S'), ('8', 'B')]
                    .into_iter()
                    .map(move |(a, b)| m.replace(a, &b.to_string()))
            })
            .collect();
        let mut fits = 0;
        for pat in &patterns {
            assert_eq!(super::super::pattern_problem(pat), None, "{pat}");
            let p = chars(pat);
            for m in models.iter().chain(&misread) {
                let m = chars(m);
                if m.len() > MAX_MODEL {
                    continue;
                }
                for budget in 0..=MAX_SWAPS {
                    let want = reference_fit(&p, &m, budget);
                    fits += usize::from(want.is_some());
                    assert_eq!(fit(&p, &m, budget), want, "{pat} / {m:?} / {budget}");
                }
            }
        }
        assert!(fits > 100, "only {fits} fits");
    }
}
