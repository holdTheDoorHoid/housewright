//! A [`Document`] as Typst source (D-43, D-80).
//!
//! **User text never becomes Typst markup.** Every string from the
//! household (names, notes, facts) is written as a Typst *string literal*
//! by [`lit`] and handed to a fixed function from [`PRELUDE`], which shows
//! it as plain text. Inside a string literal only `\` and `"` mean
//! anything, and both are escaped, so `#set`, `#import`, `$`, `*`, `_`,
//! `` ` `` and `\` print as themselves. The tests feed hostile strings
//! through the whole renderer to check it.

use std::fmt::Write;

use crate::doc::{Action, Block, CalloutKind, Document, Drawing, Photo, Section, Volume};

/// Page size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    #[default]
    Letter,
    A4,
}

impl Paper {
    fn typst(self) -> &'static str {
        match self {
            Paper::Letter => "us-letter",
            Paper::A4 => "a4",
        }
    }
}

/// A Typst string literal holding exactly `s`.
pub fn lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push(' '),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A Typst array of string literals. The trailing comma keeps a
/// one-element array an array.
fn arr(items: &[String]) -> String {
    let mut s = String::from("(");
    for i in items {
        s.push_str(&lit(i));
        s.push_str(", ");
    }
    s.push(')');
    s
}

fn arr2(rows: &[Vec<String>]) -> String {
    let mut s = String::from("(");
    for r in rows {
        s.push_str(&arr(r));
        s.push_str(", ");
    }
    s.push(')');
    s
}

fn pairs(rows: &[(String, String)]) -> String {
    let v: Vec<Vec<String>> = rows
        .iter()
        .map(|(a, b)| vec![a.clone(), b.clone()])
        .collect();
    arr2(&v)
}

fn photos(ps: &[Photo]) -> String {
    let v: Vec<Vec<String>> = ps
        .iter()
        .map(|p| vec![format!("/{}", p.file), p.caption.clone()])
        .collect();
    arr2(&v)
}

fn actions(a: &[Action]) -> String {
    let mut s = String::from("(");
    for x in a {
        let _ = write!(
            s,
            "({}, {}, {}), ",
            lit(action_icon(&x.title)),
            lit(&x.title),
            arr(&x.steps)
        );
    }
    s.push(')');
    s
}

/// A drawing as Typst arguments: numbers, plus room names, areas and
/// label texts as string literals.
fn plan(d: &Drawing) -> String {
    let nums = |v: &[i64]| {
        let mut s = String::from("(");
        for n in v {
            let _ = write!(s, "{n}, ");
        }
        s.push(')');
        s
    };
    let list = |items: Vec<String>| {
        let mut s = String::from("(");
        for i in items {
            s.push_str(&i);
            s.push_str(", ");
        }
        s.push(')');
        s
    };
    let rooms = list(
        d.rooms
            .iter()
            .map(|r| {
                format!(
                    "({}, {}, {}, {})",
                    list(r.points.iter().map(|p| nums(p)).collect()),
                    lit(&r.name),
                    lit(&r.area),
                    nums(&r.at)
                )
            })
            .collect(),
    );
    let pins = list(
        d.pins
            .iter()
            .map(|p| {
                format!(
                    "({}, {}, {}, {})",
                    p.at[0],
                    p.at[1],
                    lit(&p.number.to_string()),
                    p.strong
                )
            })
            .collect(),
    );
    let labels = list(
        d.labels
            .iter()
            .map(|l| format!("({}, {}, {})", l.at[0], l.at[1], lit(&l.text)))
            .collect(),
    );
    format!(
        "{}, {}, {}, {}, {}, {}, {}, {}, {}, ({}, {})",
        d.width.max(1),
        d.height.max(1),
        rooms,
        list(d.walls.iter().map(|w| nums(w)).collect()),
        list(d.gaps.iter().map(|w| nums(w)).collect()),
        list(d.windows.iter().map(|w| nums(w)).collect()),
        list(
            d.swings
                .iter()
                .map(|pl| list(pl.iter().map(|p| nums(p)).collect()))
                .collect()
        ),
        pins,
        labels,
        d.bar.0.max(1),
        lit(&d.bar.1)
    )
}

/// The fixed part: page setup and one function per block type. Nothing in
/// here comes from the household.
pub const PRELUDE: &str = r##"
// Colours. One primary accent and a few section accents, each with a dark
// shade (for text: strong contrast on white and on its tint, also in
// black and white) and a light tint (for backgrounds only). Colour is never
// the only signal: every coloured element also has an icon or a word.
#let hw-pal = (
  primary: (acc: rgb("#1f6f78"), dark: rgb("#124a50"), tint: rgb("#e7f2f3")),
  red: (acc: rgb("#c62828"), dark: rgb("#8b1a1a"), tint: rgb("#fcebe9")),
  // Safety (D-371): plum, not red. Red is kept for the emergency page and
  // real warnings, so a routine monthly check never reads as an alarm.
  plum: (acc: rgb("#7a3f8f"), dark: rgb("#5c2a6e"), tint: rgb("#f2e8f5")),
  blue: (acc: rgb("#1f6fb2"), dark: rgb("#154a78"), tint: rgb("#e6f0fa")),
  amber: (acc: rgb("#b7791f"), dark: rgb("#714a0c"), tint: rgb("#fcf3e2")),
  heat: (acc: rgb("#c4512b"), dark: rgb("#84331a"), tint: rgb("#fcece5")),
  green: (acc: rgb("#2e7d4f"), dark: rgb("#1c5233"), tint: rgb("#e8f4ec")),
  slate: (acc: rgb("#4a5d70"), dark: rgb("#2c3a47"), tint: rgb("#edf1f4")),
  sealed: (acc: rgb("#5b3f8c"), dark: rgb("#3b2860"), tint: rgb("#f0ebf7")),
)
#let hw-sec = state("hw-sec", "")
#let hw-theme = state("hw-theme", "primary")
#let hw-sec-icon = state("hw-sec-icon", "file-text")
#let hw-ink = luma(25)
#let hw-muted = luma(85)
#let hw-rule = luma(175)
#let hw-tint = luma(236)
#set text(font: "Lato", size: 11pt, fill: hw-ink, lang: "en", hyphenate: false)
#set par(leading: 0.62em, spacing: 0.9em)
#set table(stroke: 0.5pt + hw-rule, inset: (x: 5pt, y: 4pt))
#show table.cell.where(y: 0): set text(weight: "bold")

// A line icon (Lucide), drawn in `color`. The SVGs are compiled into the
// renderer and read by name; `name` is always one of ours.
#let hw-icon(name, size: 1em, color: hw-ink, weight: 2) = box(baseline: 15%, image(
  bytes(read("/icons/" + name + ".svg")
    .replace("currentColor", color.to-hex())
    .replace("stroke-width=\"2\"", "stroke-width=\"" + str(weight) + "\"")),
  format: "svg", width: size, height: size))

#let hw-section(short, title, theme, icon, opener, body) = {
  pagebreak(weak: true)
  hw-sec.update(short)
  hw-theme.update(theme)
  hw-sec-icon.update(icon)
  counter(page).update(1)
  let p = hw-pal.at(theme)
  if opener {
    block(width: 100%, below: 1.2em, fill: p.tint, stroke: (left: 4pt + p.acc), inset: (left: 12pt, right: 10pt, y: 9pt),
      grid(columns: (auto, 1fr), column-gutter: 10pt, align: horizon,
        hw-icon(icon, size: 22pt, color: p.acc),
        text(size: 21pt, weight: "bold", fill: p.dark, title)))
  }
  body
}
#let hw-h(p, t) = block(above: 1.5em, below: 0.65em, sticky: true, {
  text(size: 14.5pt, weight: "bold", fill: p.dark, t)
  v(-0.6em)
  line(length: 100%, stroke: 0.6pt + p.acc.lighten(35%))
})
#let hw-sub(p, t) = block(above: 1.1em, below: 0.45em, sticky: true, width: 100%,
  stroke: (top: 0.5pt + p.acc.lighten(60%)), inset: (top: 6pt),
  text(size: 11.5pt, weight: "bold", fill: p.dark, t))
#let hw-p(t) = par(t)
#let hw-note(t) = block(text(size: 10pt, fill: hw-muted, t))
#let hw-key(k) = align(center, block(stroke: 1.5pt + hw-pal.sealed.acc, inset: 14pt, radius: 4pt, above: 16pt, below: 16pt,
  text(size: 17pt, weight: "bold", tracking: 1.5pt, k)))
// An empty value is a line to write on.
#let hw-pairs(p, rows) = grid(
  columns: (32%, 1fr), column-gutter: 10pt, row-gutter: 7pt,
  ..rows.map(r => (text(size: 10pt, weight: "bold", fill: p.dark, r.at(0)),
    if r.at(1) == "" { box(width: 60%, height: 0.9em, align(bottom, line(length: 100%, stroke: 0.5pt + luma(140)))) } else { r.at(1) })).flatten()
)
// Why a life-safety job matters: a quiet line, a small shield, the source small.
#let hw-safety(p, t, src) = block(above: 0.7em, below: 0.7em, grid(columns: (auto, 1fr), column-gutter: 6pt,
  hw-icon("shield", size: 11pt, color: p.acc),
  { t; h(4pt); text(size: 8.5pt, fill: hw-muted)[(Source: #src)] }))
#let hw-zebra(p) = (_, y) => if y == 0 { p.tint } else if calc.even(y) { p.tint.lighten(55%) }
#let hw-table(p, cols, rows) = table(
  columns: cols.len(), fill: hw-zebra(p), stroke: (x: none, y: 0.5pt + hw-rule),
  table.header(..cols.map(c => text(fill: p.dark, c))),
  ..rows.flatten()
)
#let hw-check(p, cols, rows) = table(
  columns: (auto,) + (1fr,) * cols.len(), fill: hw-zebra(p), stroke: (x: none, y: 0.5pt + hw-rule),
  table.header(text(fill: p.dark)[Done], ..cols.map(c => text(fill: p.dark, c))),
  ..rows.map(r => (box(width: 11pt, height: 11pt, stroke: 0.9pt + hw-ink, radius: 1.5pt),) + r).flatten()
)
#let hw-agenda(p, groups) = columns(2, gutter: 14pt, {
  for g in groups {
    block(above: 0.9em, below: 0.35em, sticky: true, text(weight: "bold", size: 12pt, fill: p.dark, g.at(0)))
    for l in g.at(1) { block(above: 0.45em, below: 0.45em, par(hanging-indent: 1.6em, l)) }
  }
})
#let hw-bullets(p, items) = list(marker: text(fill: p.acc, sym.bullet), ..items)
#let hw-steps(p, items) = enum(numbering: n => text(fill: p.dark, weight: "bold", str(n) + "."), ..items)
#let hw-photos(ps) = grid(
  columns: (1fr, 1fr, 1fr), gutter: 8pt,
  ..ps.map(p => block(breakable: false, {
    align(center, image(p.at(0), width: 100%, height: 48mm, fit: "contain"))
    align(center, text(size: 9pt, fill: hw-muted, p.at(1)))
  }))
)
#let hw-inventory(entries) = for e in entries {
  block(breakable: false, above: 0.5em, below: 0.5em, inset: (bottom: 6pt), stroke: (bottom: 0.5pt + hw-rule), grid(
    columns: (30mm, 1fr), column-gutter: 10pt,
    if e.at(1) == none { box(width: 30mm, height: 22mm, fill: hw-tint, align(center + horizon, text(size: 8pt, fill: hw-muted, "No photo"))) }
    else { image(e.at(1), width: 30mm, height: 30mm, fit: "contain") },
    {
      text(size: 12pt, weight: "bold", e.at(0))
      v(-0.3em)
      grid(columns: (34%, 1fr), column-gutter: 8pt, row-gutter: 4pt,
        ..e.at(2).map(r => (text(size: 9.5pt, fill: hw-muted, r.at(0)), text(size: 9.5pt, r.at(1)))).flatten())
    }
  ))
}
#let hw-write(label) = block(above: 1em, below: 1.2em, grid(
  columns: (auto, 1fr), gutter: 6pt,
  text(weight: "bold", label), align(bottom, line(length: 100%, stroke: 0.6pt + hw-ink))
))
// A few ruled lines to write on ("Notes since printing").
#let hw-lines(p, label, n) = block(above: 1em, below: 0.3em, breakable: false, width: 100%, {
  text(size: 9.5pt, weight: "bold", fill: p.dark, { hw-icon("pencil-line", size: 10pt, color: p.acc); h(4pt); label })
  for i in range(n) {
    v(17pt)
    line(length: 100%, stroke: 0.5pt + luma(150))
  }
})
// A thing's card: a tinted title strip and a light border.
#let hw-card(p, title, body) = block(width: 100%, above: 1.3em, below: 1.3em, breakable: true,
  stroke: 0.8pt + p.acc.lighten(40%), radius: 4pt, {
    block(width: 100%, below: 0pt, sticky: true, fill: p.tint, radius: (top-left: 4pt, top-right: 4pt), inset: (x: 10pt, y: 7pt),
      text(size: 14pt, weight: "bold", fill: p.dark, title))
    block(width: 100%, above: 0pt, inset: (x: 10pt, top: 8pt, bottom: 10pt), body)
  })
// "Good to know" and "Safety" boxes: an icon, a word and a tint.
#let hw-callout(kind, title, items) = {
  let (icon, p) = if kind == "safety" { ("shield-alert", hw-pal.red) } else { ("lightbulb", hw-pal.primary) }
  block(width: 100%, above: 0.9em, below: 0.9em, fill: p.tint, stroke: (left: 3pt + p.acc), inset: (x: 10pt, y: 8pt),
    grid(columns: (auto, 1fr), column-gutter: 8pt,
      hw-icon(icon, size: 15pt, color: p.acc),
      {
        text(weight: "bold", fill: p.dark, title)
        if items.len() == 1 { par(items.at(0)) } else { list(marker: text(fill: p.acc, sym.bullet), ..items) }
      }))
}
// The year-round schedule.
#let hw-season = (
  all: ("calendar", hw-pal.primary),
  spring: ("sprout", hw-pal.green),
  summer: ("sun", hw-pal.amber),
  autumn: ("leaf", hw-pal.heat),
  winter: ("snowflake", hw-pal.blue),
  years: ("history", hw-pal.slate),
  needed: ("bell", hw-pal.slate),
  once: ("check", hw-pal.slate),
)
#let hw-year(groups) = for g in groups {
  let (icon, p) = hw-season.at(g.at(1))
  block(width: 100%, above: 1.3em, below: 0.5em, sticky: true, fill: p.tint, stroke: (left: 3pt + p.acc), inset: (x: 10pt, y: 6pt),
    grid(columns: (auto, 1fr), column-gutter: 8pt, align: horizon,
      hw-icon(icon, size: 16pt, color: p.acc),
      text(size: 13pt, weight: "bold", fill: p.dark, g.at(0))))
  for m in g.at(2) {
    if m.at(0) != "" {
      block(above: 0.8em, below: 0.25em, sticky: true, inset: (left: 4pt),
        text(size: 10pt, weight: "bold", fill: p.dark, tracking: 1pt, upper(m.at(0))))
    }
    for j in m.at(1) {
      block(above: 0.2em, below: 0.2em, breakable: false, inset: (left: 4pt, top: 4pt, bottom: 3pt), stroke: (bottom: 0.4pt + luma(215)), width: 100%,
        grid(columns: (1fr, 46mm), column-gutter: 12pt, align: bottom,
          par(hanging-indent: 1em, {
            text(size: 10.5pt, weight: "bold", j.at(0))
            h(6pt)
            text(size: 9pt, fill: hw-muted, j.at(1))
          }),
          grid(columns: (auto, 1fr), column-gutter: 4pt, align: bottom,
            text(size: 8.5pt, fill: hw-muted, if j.at(1).starts-with("Once") { "Done on" } else { "Last done" }),
            line(length: 100%, stroke: 0.5pt + luma(140)))))
    }
  }
}
// A job's log: the most recent rows, then blank rows to write in.
#let hw-log(p, title, cols, rows, blank) = block(breakable: false, width: 100%, above: 1.1em, below: 0.5em, {
  block(below: 0.4em, sticky: true, text(size: 11.5pt, weight: "bold", fill: p.dark, title))
  table(
    columns: (25mm,) + (1fr,) * (cols.len() - 2) + (1.5fr,),
    fill: hw-zebra(p), stroke: (x: none, y: 0.5pt + hw-rule), inset: (x: 5pt, y: 4pt),
    table.header(..cols.map(c => text(size: 9.5pt, fill: p.dark, c))),
    ..rows.map(r => r.map(c => text(size: 10pt, c))).flatten(),
    ..range(blank).map(_ => (box(height: 13pt),) + ([],) * (cols.len() - 1)).flatten()
  )
})
// The front cover of a main volume.
#let hw-front(title, household, edition, inside) = {
  let p = hw-pal.primary
  v(4mm)
  block(width: 100%, fill: p.tint, stroke: (top: 5pt + p.acc), inset: (x: 18pt, top: 20pt, bottom: 22pt),
    grid(columns: (1fr, auto), column-gutter: 14pt, align: horizon,
      {
        text(size: 10pt, weight: "bold", fill: p.acc, tracking: 1.6pt, upper(edition))
        v(0.1em)
        text(size: 32pt, weight: "bold", fill: p.dark, title)
        if household != "" {
          v(-0.2em)
          text(size: 15pt, household)
        }
      },
      hw-icon("house", size: 64pt, color: p.acc, weight: 1.4)))
  v(5pt)
  grid(columns: (1fr, auto),
    text(size: 10.5pt, fill: hw-muted)[Meant to last a year or two. Write changes in the blank spaces.],
    text(size: 10.5pt, weight: "bold", fill: p.dark)[Printed #hw-printed])
  v(20pt)
  text(size: 14pt, weight: "bold", fill: p.dark)[What's inside]
  v(-0.6em)
  line(length: 100%, stroke: 0.6pt + p.acc.lighten(35%))
  v(4pt)
  let half = calc.ceil(inside.len() / 2)
  let entry(i) = block(above: 0.7em, below: 0.7em, grid(columns: (18pt, 1fr), column-gutter: 8pt, align: horizon,
    hw-icon(i.at(1), size: 15pt, color: hw-pal.at(i.at(0)).acc),
    text(size: 11.5pt, i.at(2))))
  grid(columns: (1fr, 1fr), column-gutter: 16pt,
    { for i in inside.slice(0, half) { entry(i) } },
    { for i in inside.slice(half) { entry(i) } })
  v(1fr)
  block(width: 100%, stroke: 1.5pt + hw-pal.red.acc, radius: 4pt, inset: (x: 12pt, y: 10pt),
    grid(columns: (auto, 1fr), column-gutter: 10pt, align: horizon,
      hw-icon("triangle-alert", size: 22pt, color: hw-pal.red.acc),
      {
        text(size: 13pt, weight: "bold", fill: hw-pal.red.dark)[In an emergency, turn to the next page.]
        linebreak()
        text(size: 10.5pt)[Where to shut off the water, gas and power, and who to call.]
      }))
}
// The cover of an inventory or an inspection.
#let hw-cover(title, subtitle, lines) = {
  let p = hw-pal.primary
  v(14%)
  block(width: 100%, fill: p.tint, stroke: (top: 5pt + p.acc), inset: (x: 18pt, top: 18pt, bottom: 20pt), {
    text(size: 30pt, weight: "bold", fill: p.dark, title)
    v(0.1em)
    text(size: 16pt, subtitle)
  })
  v(1.2em)
  for l in lines { par(text(size: 12pt, l)) }
}
// The sealed volume's cover: unmistakably different.
#let hw-cover-sealed(title, subtitle, lines) = {
  let p = hw-pal.sealed
  block(width: 100%, height: 100%, stroke: 2.5pt + p.acc, radius: 6pt, inset: 22pt, {
    align(center, {
      v(10pt)
      hw-icon("lock", size: 58pt, color: p.acc, weight: 1.6)
      v(6pt)
      text(size: 44pt, weight: "bold", fill: p.dark, tracking: 8pt)[SEALED]
      v(-0.4em)
      text(size: 17pt, weight: "bold", fill: p.dark)[Keep in a safe place]
      v(4pt)
      line(length: 60%, stroke: 1pt + p.acc)
      v(10pt)
      text(size: 24pt, weight: "bold", title)
      linebreak()
      text(size: 14pt, subtitle)
    })
    v(14pt)
    for l in lines { par(text(size: 11.5pt, l)) }
    v(1fr)
    block(width: 100%, fill: p.tint, inset: 12pt, radius: 4pt, {
      text(size: 10pt, weight: "bold", fill: p.dark)[Printed #hw-printed]
      v(6pt)
      grid(columns: (auto, 1fr, auto, 1fr), column-gutter: 6pt, row-gutter: 16pt, align: bottom,
        text(size: 10.5pt)[Sealed on], line(length: 100%, stroke: 0.6pt + hw-ink),
        text(size: 10.5pt)[by], line(length: 100%, stroke: 0.6pt + hw-ink),
        text(size: 10.5pt)[Kept at], grid.cell(colspan: 3, line(length: 100%, stroke: 0.6pt + hw-ink)))
    })
  })
}
#let hw-em-icon(name, f) = box(fill: hw-pal.red.tint, radius: 4pt, inset: 5pt * f,
  hw-icon(name, size: 24pt * f, color: hw-pal.red.acc))
#let hw-emergency-at(f, shutoffs, photos, calls, actions) = {
  let r = hw-pal.red
  set text(size: 13pt * f)
  set par(spacing: 0.5em, leading: 0.5em)
  grid(columns: (1.15fr, 1fr), gutter: 14pt,
    block({
      text(size: 16pt * f, weight: "bold", fill: r.dark)[Shut it off]
      v(0.3em)
      if shutoffs.len() == 0 {
        text(fill: hw-muted)[Not recorded yet. Write it here:]
        v(2.2em)
        line(length: 100%, stroke: 0.6pt + hw-ink)
      }
      for s in shutoffs {
        block(below: 0.75em, breakable: false,
          grid(columns: (auto, 1fr), column-gutter: 8pt,
            hw-em-icon(s.at(0), f),
            {
              text(weight: "bold", s.at(1))
              linebreak()
              s.at(2)
            }))
      }
    }),
    block(fill: r.tint, stroke: (left: 3pt + r.acc), inset: 9pt, width: 100%, {
      text(size: 16pt * f, weight: "bold", fill: r.dark, { hw-icon("phone", size: 15pt * f, color: r.acc); h(5pt); [Who to call] })
      v(0.3em)
      block(below: 0.8em, {
        text(weight: "bold")[Fire, gas, carbon monoxide, injury]
        linebreak()
        text(size: 17pt * f, weight: "bold", fill: r.dark)[911]
        text(size: 10pt * f)[ (or your local emergency number)]
      })
      for c in calls {
        block(below: 0.8em, breakable: false, {
          text(weight: "bold", c.at(0))
          linebreak()
          c.at(1)
        })
      }
    }),
  )
  if photos.len() > 0 {
    v(0.3em)
    grid(columns: (1fr,) * calc.max(photos.len(), 3), gutter: 8pt,
      ..photos.map(p => block(breakable: false, {
        align(center, image(p.at(0), width: 100%, height: 36mm * f, fit: "contain"))
        align(center, text(size: 9pt, fill: hw-muted, p.at(1)))
      })))
  }
  v(0.5em)
  set text(size: 12pt * f)
  grid(columns: (1fr, 1fr), gutter: 9pt,
    ..actions.map(a => block(stroke: 1.2pt + r.acc, inset: 8pt, radius: 4pt, width: 100%, breakable: false, {
      text(size: 14pt * f, weight: "bold", fill: r.dark, { hw-icon(a.at(0), size: 14pt * f, color: r.acc); h(5pt); a.at(1) })
      v(0.15em)
      enum(spacing: 0.45em, numbering: n => text(weight: "bold", fill: r.dark, str(n) + "."), ..a.at(2))
    })))
}
// A floor plan, scaled to the page width (and at most 165mm tall).
// Coordinates are plan millimetres; `s` is the length of one of them.
#let hw-plan(pw, ph, rooms, walls, gaps, windows, swings, pins, labels, bar) = layout(size => {
  let s = calc.min(size.width / pw, 165mm / ph)
  let mark(x, y, body) = place(center + horizon, dx: x * s - pw * s / 2, dy: y * s - ph * s / 2, body)
  let seg(l, st) = place(top + left, line(start: (l.at(0) * s, l.at(1) * s), end: (l.at(2) * s, l.at(3) * s), stroke: st))
  block(breakable: false, below: 0.8em, width: 100%, align(center, box(width: pw * s, height: ph * s, {
    for r in rooms {
      place(top + left, polygon(fill: hw-tint, stroke: 0.4pt + hw-rule, ..r.at(0).map(p => (p.at(0) * s, p.at(1) * s))))
    }
    for l in walls { seg(l, (paint: hw-ink, thickness: calc.max(l.at(4) * s, 1.4pt), cap: "square")) }
    for l in gaps { seg(l, (paint: white, thickness: calc.max(l.at(4) * s, 1.4pt) + 1pt, cap: "butt")) }
    for l in windows { seg(l, 0.9pt + hw-ink) }
    for pl in swings {
      for i in range(pl.len() - 1) {
        let a = pl.at(i)
        let b = pl.at(i + 1)
        seg((a.at(0), a.at(1), b.at(0), b.at(1)), 0.5pt + hw-muted)
      }
    }
    for r in rooms {
      mark(r.at(3).at(0), r.at(3).at(1), align(center, {
        text(size: 9pt, weight: "bold", r.at(1))
        linebreak()
        text(size: 8pt, fill: hw-muted, r.at(2))
      }))
    }
    for l in labels { mark(l.at(0), l.at(1), text(size: 8pt, style: "italic", l.at(2))) }
    for p in pins {
      mark(p.at(0), p.at(1), box(width: 5.4mm, height: 5.4mm, radius: 50%,
        fill: if p.at(3) { hw-ink } else { white }, stroke: 0.9pt + hw-ink,
        align(center + horizon, text(size: 7.5pt, weight: "bold", fill: if p.at(3) { white } else { hw-ink }, p.at(2)))))
    }
  })))
  block(below: 1em, {
    box(width: bar.at(0) * s, height: 1.6mm, stroke: 0.6pt + hw-ink, fill: hw-tint)
    h(6pt)
    text(size: 9pt, fill: hw-muted, bar.at(1))
  })
})
// The emergency page is one page, always (D-42): if a household has
// recorded a lot, the type gets smaller until it fits. 24mm is left for
// the section opener above it.
#let hw-emergency(shutoffs, photos, calls, actions) = layout(size => {
  let room = size.height - 24mm
  // Read in a crisis: body text never below 11pt (13pt x 0.85). A page
  // that still does not fit carries on overleaf rather than shrinking.
  let chosen = 0.85
  let fits = false
  for f in (1.0, 0.94, 0.88, 0.85) {
    let h = measure(block(width: size.width, hw-emergency-at(f, shutoffs, photos, calls, actions))).height
    if h <= room {
      chosen = f
      fits = true
      break
    }
  }
  if not fits {
    block(below: 0.6em, text(size: 12pt, weight: "bold")[This page continues on the back.])
  }
  hw-emergency-at(chosen, shutoffs, photos, calls, actions)
})
"##;

/// Every icon the typesetter may name. Each is a file in `icons/`,
/// compiled into the renderer (checked by a test there).
pub const ICONS: &[&str] = &[
    "bell",
    "book-open",
    "calendar",
    "check",
    "clipboard-list",
    "droplet",
    "file-text",
    "flame",
    "hammer",
    "history",
    "house",
    "info",
    "key-round",
    "leaf",
    "lightbulb",
    "lock",
    "map",
    "pencil-line",
    "phone",
    "shield",
    "shield-alert",
    "siren",
    "snowflake",
    "sprout",
    "sun",
    "tree-deciduous",
    "triangle-alert",
    "users",
    "washing-machine",
    "wrench",
    "zap",
    "zap-off",
];

/// A section's colour and icon, from its key (never from household text).
pub fn look(key: &str) -> (&'static str, &'static str) {
    match key {
        "emergency" => ("red", "triangle-alert"),
        "about" => ("primary", "book-open"),
        "glance" => ("primary", "clipboard-list"),
        "house" => ("primary", "house"),
        "facts" => ("slate", "info"),
        "things:safety" => ("plum", "shield"),
        "things:plumbing" => ("blue", "droplet"),
        "things:heating_cooling" => ("heat", "flame"),
        "things:electrical" => ("amber", "zap"),
        "things:appliances" => ("primary", "washing-machine"),
        "things:structure" => ("slate", "hammer"),
        "things:exterior" => ("green", "tree-deciduous"),
        "things:yard" => ("green", "leaf"),
        "things:general" => ("primary", "wrench"),
        "calendar" => ("primary", "calendar"),
        "history" => ("slate", "history"),
        "documents" => ("slate", "file-text"),
        "contacts" => ("primary", "phone"),
        "accounts" => ("slate", "users"),
        "cover" | "things" | "signoff" => ("primary", "clipboard-list"),
        "totals" => ("slate", "file-text"),
        "sealed:recovery" => ("sealed", "key-round"),
        "sealed:accounts" => ("sealed", "users"),
        k if k.starts_with("sealed:") => ("sealed", "lock"),
        k if k.starts_with("plan") => ("slate", "map"),
        k if k.starts_with("room:") => ("primary", "house"),
        _ => ("primary", "file-text"),
    }
}

/// The picture beside a shutoff on the emergency page, from its label.
fn shutoff_icon(label: &str) -> &'static str {
    let l = label.to_lowercase();
    if l.contains("gas") || l.contains("propane") || l.contains("oil") {
        "flame"
    } else if l.contains("water") || l.contains("well") || l.contains("valve") {
        "droplet"
    } else if l.contains("electric")
        || l.contains("breaker")
        || l.contains("panel")
        || l.contains("power")
        || l.contains("fuse")
    {
        "zap"
    } else {
        "triangle-alert"
    }
}

/// The picture beside an emergency action box, from its (fixed) title.
fn action_icon(title: &str) -> &'static str {
    match title {
        "Gas smell" => "flame",
        "Carbon monoxide alarm" => "siren",
        "Water leak" => "droplet",
        "No power" => "zap-off",
        _ => "triangle-alert",
    }
}

const YEAR_KINDS: [&str; 8] = [
    "all", "spring", "summer", "autumn", "winter", "years", "needed", "once",
];

fn block(out: &mut String, b: &Block, theme: &str) {
    // The section's palette entry; `theme` is one of ours (see `look`).
    let p = format!("hw-pal.{theme}");
    match b {
        Block::Heading { text } => {
            let _ = writeln!(out, "#hw-h({p}, {})", lit(text));
        }
        Block::Subheading { text } => {
            let _ = writeln!(out, "#hw-sub({p}, {})", lit(text));
        }
        Block::Para { text } => {
            let _ = writeln!(out, "#hw-p({})", lit(text));
        }
        Block::Note { text } => {
            let _ = writeln!(out, "#hw-note({})", lit(text));
        }
        Block::RecoveryKey { key } => match key {
            Some(k) => {
                let _ = writeln!(out, "#hw-key({})", lit(k));
            }
            None => {
                let _ = writeln!(out, "#hw-p({})", lit(crate::doc::RECOVERY_NOT_HERE));
            }
        },
        Block::Pairs { rows } => {
            let _ = writeln!(out, "#hw-pairs({p}, {})", pairs(rows));
        }
        Block::Table { columns, rows } => {
            let _ = writeln!(out, "#hw-table({p}, {}, {})", arr(columns), arr2(rows));
        }
        Block::Agenda { groups } => {
            let mut g = String::from("(");
            for (h, lines) in groups {
                let _ = write!(g, "({}, {}), ", lit(h), arr(lines));
            }
            g.push(')');
            let _ = writeln!(out, "#hw-agenda({p}, {g})");
        }
        Block::Checklist { columns, rows } => {
            let _ = writeln!(out, "#hw-check({p}, {}, {})", arr(columns), arr2(rows));
        }
        Block::Bullets { items } => {
            let _ = writeln!(out, "#hw-bullets({p}, {})", arr(items));
        }
        Block::Steps { items } => {
            let _ = writeln!(out, "#hw-steps({p}, {})", arr(items));
        }
        Block::Photos { photos: ps } => {
            let _ = writeln!(out, "#hw-photos({})", photos(ps));
        }
        Block::WriteIn { label } => {
            let _ = writeln!(out, "#hw-write({})", lit(label));
        }
        Block::SafetyLine { text, source } => {
            let _ = writeln!(out, "#hw-safety({p}, {}, {})", lit(text), lit(source));
        }
        Block::Lines { label, lines } => {
            let _ = writeln!(out, "#hw-lines({p}, {}, {})", lit(label), lines.min(&12));
        }
        Block::Plan { drawing } => {
            let _ = writeln!(out, "#hw-plan({})", plan(drawing));
        }
        Block::Inventory { entries } => {
            let mut e = String::from("(");
            for x in entries {
                let photo = match &x.photo {
                    Some(f) => lit(&format!("/{f}")),
                    None => "none".into(),
                };
                let _ = write!(e, "({}, {}, {}), ", lit(&x.name), photo, pairs(&x.rows));
            }
            e.push(')');
            let _ = writeln!(out, "#hw-inventory({e})");
        }
        Block::Cover {
            title,
            subtitle,
            lines,
        } => {
            let f = if theme == "sealed" {
                "hw-cover-sealed"
            } else {
                "hw-cover"
            };
            let _ = writeln!(
                out,
                "#{f}({}, {}, {})",
                lit(title),
                lit(subtitle),
                arr(lines)
            );
        }
        Block::Front {
            title,
            household,
            edition,
            inside,
        } => {
            let mut v = String::from("(");
            for (key, t) in inside {
                let (th, icon) = look(key);
                let _ = write!(v, "({}, {}, {}), ", lit(th), lit(icon), lit(t));
            }
            v.push(')');
            let _ = writeln!(
                out,
                "#hw-front({}, {}, {}, {v})",
                lit(title),
                lit(household),
                lit(edition)
            );
        }
        Block::Card { title, blocks } => {
            let _ = writeln!(out, "#hw-card({p}, {})[", lit(title));
            for b in blocks {
                block(out, b, theme);
            }
            out.push_str("]\n");
        }
        Block::Callout { kind, title, items } => {
            let k = match kind {
                CalloutKind::GoodToKnow => "info",
                CalloutKind::Safety => "safety",
            };
            let _ = writeln!(
                out,
                "#hw-callout({}, {}, {})",
                lit(k),
                lit(title),
                arr(items)
            );
        }
        Block::Year { groups } => {
            let mut g = String::from("(");
            for x in groups {
                let kind = if YEAR_KINDS.contains(&x.kind.as_str()) {
                    x.kind.as_str()
                } else {
                    "all"
                };
                let mut months = String::from("(");
                for (m, jobs) in &x.months {
                    let _ = write!(months, "({}, {}), ", lit(m), pairs(jobs));
                }
                months.push(')');
                let _ = write!(g, "({}, {}, {months}), ", lit(&x.title), lit(kind));
            }
            g.push(')');
            let _ = writeln!(out, "#hw-year({g})");
        }
        Block::Log {
            title,
            columns,
            rows,
            blank,
        } => {
            // The log's columns are ours; at least two keep the widths sane.
            let mut cols = columns.clone();
            while cols.len() < 2 {
                cols.push(String::new());
            }
            let _ = writeln!(
                out,
                "#hw-log({p}, {}, {}, {}, {})",
                lit(title),
                arr(&cols),
                arr2(rows),
                blank.min(&20)
            );
        }
        Block::Emergency {
            shutoffs,
            photos: ps,
            calls,
            actions: a,
        } => {
            let mut sh = String::from("(");
            for (label, place) in shutoffs {
                let _ = write!(
                    sh,
                    "({}, {}, {}), ",
                    lit(shutoff_icon(label)),
                    lit(label),
                    lit(place)
                );
            }
            sh.push(')');
            let _ = writeln!(
                out,
                "#hw-emergency({sh}, {}, {}, {})",
                photos(ps),
                pairs(calls),
                actions(a)
            );
        }
    }
}

fn section(out: &mut String, s: &Section) {
    let (theme, icon) = look(&s.key);
    // Covers have no opener band and no footer.
    let cover = s
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Cover { .. } | Block::Front { .. }));
    let short = if cover { "" } else { s.short.as_str() };
    let _ = writeln!(
        out,
        "#hw-section({}, {}, {}, {}, {})[",
        lit(short),
        lit(&s.title),
        lit(theme),
        lit(icon),
        !cover
    );
    for b in &s.blocks {
        block(out, b, theme);
    }
    out.push_str("]\n");
}

/// The whole Typst source for one document.
pub fn source(doc: &Document, printed: &str, paper: Paper) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "#set document(title: {})", lit(&doc.title));
    // `printed` is our own formatted date, but escape it anyway.
    let _ = writeln!(out, "#let hw-printed = {}", lit(printed));
    out.push_str(PRELUDE);
    let footer_left = match doc.volume {
        Volume::Main => doc.title.clone(),
        Volume::Sealed => format!("SEALED. {}", doc.title),
    };
    let _ = writeln!(
        out,
        "#set page(paper: \"{}\", margin: (x: 18mm, top: 16mm, bottom: 22mm), footer: context {{
  let sec = hw-sec.get()
  if sec != \"\" {{
    let p = hw-pal.at(hw-theme.get())
    line(length: 100%, stroke: 0.6pt + p.acc)
    v(-5pt)
    set text(size: 9pt, fill: hw-muted)
    grid(columns: (auto, 1fr, auto), column-gutter: 10pt, align: horizon,
      {{ hw-icon(hw-sec-icon.get(), size: 11pt, color: p.acc); h(4pt); text(weight: \"bold\", fill: p.dark)[#sec #counter(page).display()] }},
      align(center, {}),
      [Printed #hw-printed])
  }}
}})",
        paper.typst(),
        lit(&footer_left),
    );
    for s in &doc.sections {
        section(&mut out, s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_escape_everything_that_means_something() {
        assert_eq!(lit("plain"), "\"plain\"");
        assert_eq!(lit("a\"b"), "\"a\\\"b\"");
        assert_eq!(lit("back\\slash"), "\"back\\\\slash\"");
        assert_eq!(lit("two\nlines"), "\"two\\nlines\"");
        assert_eq!(lit("bell\u{7}"), "\"bell \"");
        // Markup characters need nothing inside a string literal.
        assert_eq!(lit("#set $x$ *b* _i_ `c`"), "\"#set $x$ *b* _i_ `c`\"");
    }

    #[test]
    fn every_section_look_uses_a_known_icon_and_colour() {
        let themes = [
            "primary", "red", "plum", "blue", "amber", "heat", "green", "slate", "sealed",
        ];
        for key in [
            "emergency",
            "about",
            "glance",
            "house",
            "facts",
            "plan:1",
            "things:safety",
            "things:plumbing",
            "things:heating_cooling",
            "things:electrical",
            "things:appliances",
            "things:structure",
            "things:exterior",
            "things:yard",
            "things:general",
            "calendar",
            "history",
            "documents",
            "contacts",
            "accounts",
            "cover",
            "sealed:cover",
            "sealed:recovery",
            "room:0",
            "anything",
        ] {
            let (t, i) = look(key);
            assert!(themes.contains(&t), "{key}");
            assert!(PRELUDE.contains(&format!("  {t}: (acc:")), "{t}");
            assert!(ICONS.contains(&i), "{key}: {i}");
        }
        for l in [
            "Water main",
            "Gas shutoff",
            "Electrical panel",
            "Attic hatch",
        ] {
            assert!(ICONS.contains(&shutoff_icon(l)));
        }
    }

    #[test]
    fn arrays_of_one_stay_arrays() {
        assert_eq!(arr(&["x".into()]), "(\"x\", )");
        assert_eq!(arr(&[]), "()");
    }
}
