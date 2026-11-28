//! Contractors' job history (D-28): which completions a contractor did,
//! what they cost, and where. Pure over the store's records.
//!
//! A completion is linked to a contractor after Done (P1) by a
//! [`CompletionDetail`]: the latest detail that names a contractor, or
//! says "not a contractor after all", wins; otherwise the completion's own
//! `contractor` field (another program, older data) counts.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;

use crate::costs::{effective, effective_costs};
use crate::error::Result;
use crate::ids::{CompletionId, ContractorId, ItemId, MemberId, RoomId, TaskId};
use crate::model::{
    Completion, CompletionDetail, Contractor, ContractorRating, CostLine, Item, Task,
};
use crate::store::Store;

/// Who did a completion, as far as the household has said.
pub fn effective_contractor(c: &Completion, details: &[CompletionDetail]) -> Option<ContractorId> {
    let latest = details
        .iter()
        .filter(|d| d.completion == c.id && (d.contractor.is_some() || d.contractor_cleared))
        .max_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)));
    match latest {
        Some(d) if d.contractor_cleared => None,
        Some(d) => d.contractor,
        None => c.contractor,
    }
}

/// One job a contractor did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Job {
    pub completion: CompletionId,
    pub task: TaskId,
    pub task_title: String,
    pub at: Timestamp,
    pub item: Option<ItemId>,
    pub item_name: Option<String>,
    pub room: Option<RoomId>,
    pub lines: Vec<CostLine>,
    /// The cost in the household's currency, in minor units.
    pub total: i64,
}

/// Every job, newest first, grouped by contractor. Voided completions do
/// not count.
pub fn jobs(store: &Store) -> Result<BTreeMap<ContractorId, Vec<Job>>> {
    let currency = store.household()?.currency().to_string();
    let tasks: BTreeMap<TaskId, Task> = store
        .list::<Task>()?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let items: BTreeMap<ItemId, Item> = store
        .list::<Item>()?
        .into_iter()
        .map(|i| (i.id, i))
        .collect();
    let mut details: BTreeMap<CompletionId, Vec<CompletionDetail>> = BTreeMap::new();
    for d in store.list::<CompletionDetail>()? {
        details.entry(d.completion).or_default().push(d);
    }
    let mut out: BTreeMap<ContractorId, Vec<Job>> = BTreeMap::new();
    for c in effective(store.list::<Completion>()?) {
        let ds = details.get(&c.id).map(Vec::as_slice).unwrap_or(&[]);
        let Some(k) = effective_contractor(&c, ds) else {
            continue;
        };
        let Some(t) = tasks.get(&c.task) else {
            continue;
        };
        let lines = effective_costs(&c, ds);
        let total = lines
            .iter()
            .filter(|l| l.amount.currency == currency)
            .map(|l| l.amount.minor)
            .sum();
        let item = t.item.and_then(|i| items.get(&i));
        out.entry(k).or_default().push(Job {
            completion: c.id,
            task: t.id,
            task_title: t.title.clone(),
            at: c.at,
            item: t.item,
            item_name: item.map(|i| i.name.clone()),
            room: item.and_then(|i| i.room).or(t.room),
            lines,
            total,
        });
    }
    for v in out.values_mut() {
        v.sort_by_key(|j| std::cmp::Reverse(j.at));
    }
    Ok(out)
}

/// The household's opinion of a contractor (D-155): each person's own
/// rating, and the household score worked out from them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Opinion {
    /// Each person's latest rating of this contractor, oldest first.
    pub ratings: Vec<ContractorRating>,
    /// A rating saved before ratings were per person (on the contractor
    /// itself): counted as one more voice.
    pub earlier: Option<(Option<u8>, Option<bool>)>,
    /// The average of the 1 to 5 ratings, to one decimal place.
    pub average: Option<f64>,
    /// How many ratings the average is of.
    pub count: usize,
    pub yes: usize,
    pub no: usize,
}

impl Opinion {
    /// Whether the household would hire them again: more people said yes
    /// than no (a tie with at least one yes counts as yes).
    pub fn would_hire_again(&self) -> bool {
        self.yes > 0 && self.yes >= self.no
    }

    pub fn of(&self, member: MemberId) -> Option<&ContractorRating> {
        self.ratings.iter().find(|r| r.member == member)
    }
}

/// Work out the household's opinion of `c` from everyone's ratings.
pub fn opinion(c: &Contractor, all: &[ContractorRating]) -> Opinion {
    let mut latest: BTreeMap<MemberId, &ContractorRating> = BTreeMap::new();
    for r in all.iter().filter(|r| r.contractor == c.id) {
        let newer = latest
            .get(&r.member)
            .is_none_or(|o| (r.at, r.id) > (o.at, o.id));
        if newer {
            latest.insert(r.member, r);
        }
    }
    let mut ratings: Vec<ContractorRating> = latest
        .into_values()
        .filter(|r| r.rating.is_some() || r.would_hire_again.is_some())
        .cloned()
        .collect();
    ratings.sort_by_key(|r| r.at);
    let earlier = (c.private_rating.is_some() || c.would_hire_again.is_some())
        .then_some((c.private_rating, c.would_hire_again));
    let stars: Vec<u8> = ratings
        .iter()
        .filter_map(|r| r.rating)
        .chain(earlier.and_then(|e| e.0))
        .filter(|r| (1..=5).contains(r))
        .collect();
    let votes: Vec<bool> = ratings
        .iter()
        .filter_map(|r| r.would_hire_again)
        .chain(earlier.and_then(|e| e.1))
        .collect();
    let average = (!stars.is_empty()).then(|| {
        let sum: u32 = stars.iter().map(|&s| s as u32).sum();
        (sum as f64 * 10.0 / stars.len() as f64).round() / 10.0
    });
    Opinion {
        ratings,
        earlier,
        average,
        count: stars.len(),
        yes: votes.iter().filter(|v| **v).count(),
        no: votes.iter().filter(|v| !**v).count(),
    }
}
