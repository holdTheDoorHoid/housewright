//! Taking turns (D-350): a recurring task can pass between people. After
//! one of them marks it done, the next one on the list owns it. Pure; the
//! store applies it.

use crate::ids::MemberId;

/// Whose turn it is after `did_it` finished the job. `rotation` holds only
/// people still in the household (the caller filters). Counts from the
/// person who did it when they are on the list (they took their turn, or
/// someone else's), otherwise from the current owner. `None` when there is
/// no list.
pub fn next_turn(rotation: &[MemberId], owner: MemberId, did_it: MemberId) -> Option<MemberId> {
    if rotation.is_empty() {
        return None;
    }
    let from = rotation
        .iter()
        .position(|m| *m == did_it)
        .or_else(|| rotation.iter().position(|m| *m == owner));
    Some(match from {
        Some(i) => rotation[(i + 1) % rotation.len()],
        None => rotation[0],
    })
}

/// The one after the current owner, to say "then Sam".
pub fn after(rotation: &[MemberId], owner: MemberId) -> Option<MemberId> {
    if rotation.len() < 2 {
        return None;
    }
    let i = rotation.iter().position(|m| *m == owner)?;
    Some(rotation[(i + 1) % rotation.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_go_round_from_whoever_did_it() {
        let (a, b, c, x) = (
            MemberId::new(),
            MemberId::new(),
            MemberId::new(),
            MemberId::new(),
        );
        let r = [a, b, c];
        assert_eq!(next_turn(&r, a, a), Some(b));
        assert_eq!(next_turn(&r, c, c), Some(a));
        // B did A's turn: the next is C, B's turn is used up.
        assert_eq!(next_turn(&r, a, b), Some(c));
        // Someone not on the list did it: count from the owner.
        assert_eq!(next_turn(&r, b, x), Some(c));
        // The owner is not on the list either: start at the top.
        assert_eq!(next_turn(&r, x, x), Some(a));
        assert_eq!(next_turn(&[], a, a), None);
        assert_eq!(after(&r, c), Some(a));
        assert_eq!(after(&[a], a), None);
    }
}
