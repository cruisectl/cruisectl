//! Which programs the holder of an agent may end. All of this is made up, so nothing here can
//! end anything.

use super::super::holder::ours::{Answer, Ours};
use crate::family::Process;

const ME: i32 = 500;

fn one(id: i32, parent: i32, session: i32) -> Process {
    Process {
        id,
        parent,
        session,
        start: 7,
    }
}

fn ours() -> Ours {
    Ours::new(ME, [1, 40, 41, ME])
}

/// All that aren't in the list are refused.
fn among(ours: &mut Ours, readable: &[Process], refused: &[i32]) -> Vec<i32> {
    let mut there = vec![1, 40, 41, ME];
    there.extend(readable.iter().map(|one| one.id));
    there.extend(refused);
    let ask = |id| {
        assert!(![1, 40, 41, ME].contains(&id), "{id} was asked");
        let one = readable.iter().find(|one| one.id == id);
        one.map_or(Answer::Refused, |one| Answer::One(*one))
    };
    let found = ours.among(&there, ask).ours;
    found.into_iter().map(|one| one.id).collect()
}

#[test]
fn all_that_come_from_the_agent_are_its_own() {
    let agent = one(501, ME, ME);
    // The second one has a lower number, since the numbers begin again.
    let children = [agent, one(502, 501, ME), one(90, 502, 90), one(91, 90, 90)];
    assert_eq!(among(&mut ours(), &children, &[]), [90, 91, 501, 502]);
}

#[test]
fn who_leaves_its_parent_is_still_known() {
    let mut ours = ours();
    assert_eq!(
        among(&mut ours, &[one(501, ME, ME), one(502, 501, ME)], &[]),
        [501, 502]
    );
    // Its session is new too, and the sandbox has shown a stranger.
    let now = [one(502, 1, 502), one(600, 40, 40)];
    assert_eq!(among(&mut ours, &now, &[]), [502]);
    // The first one of the session is gone.
    assert_eq!(
        among(&mut ours, &[one(503, 1, ME), one(600, 40, 40)], &[]),
        [503]
    );
}

#[test]
fn who_was_there_before_is_never_asked_and_never_ended() {
    assert!(among(&mut ours(), &[], &[]).is_empty());
}

#[test]
fn who_is_refused_is_asked_only_once() {
    let mut ours = ours();
    assert!(among(&mut ours, &[], &[600]).is_empty());
    let there = [1, 40, 41, ME, 600];
    let found = ours.among(&there, |id| panic!("{id} was asked again"));
    assert!(found.ours.is_empty() && found.are_all);
}

/// Else the holder would say too early that nobody is left.
#[test]
fn who_belongs_to_nobody_for_a_moment_is_noticed() {
    let left = one(502, 501, ME + 1);
    let found = ours().among(&[1, ME, 501, 502], |id| match id {
        502 => Answer::One(left),
        _ => Answer::Nobody,
    });
    assert!(found.ours.is_empty() && !found.are_all);
}

#[test]
fn the_number_of_an_empty_session_can_go_to_a_stranger() {
    let mut ours = ours();
    let agent = one(501, ME, ME);
    assert_eq!(
        among(&mut ours, &[agent, one(502, 501, 502)], &[]),
        [501, 502]
    );
    assert_eq!(among(&mut ours, &[agent], &[]), [501]);
    let stranger = Process {
        start: 9,
        ..one(502, 40, 502)
    };
    assert_eq!(among(&mut ours, &[agent, stranger], &[]), [501]);
}

/// Between two looks, all of a session of the agent ended, and its number went to others.
#[test]
fn a_session_with_the_number_of_an_ended_one_is_not_ours() {
    let agent = one(501, ME, ME);
    let later = |id, parent| Process {
        start: 9,
        ..one(id, parent, 502)
    };
    // It comes from a terminal that was open before, or nobody knows from whom.
    for parent in [40, 1] {
        let mut ours = ours();
        let before = [agent, one(502, 501, 502)];
        assert_eq!(among(&mut ours, &before, &[]), [501, 502]);
        let now = [agent, later(502, parent), later(503, 502), one(600, 40, 40)];
        assert_eq!(among(&mut ours, &now, &[]), [501], "{parent}");
    }
}

/// Not even if it was in a session of the agent.
#[test]
fn who_comes_from_a_stranger_is_one() {
    let found = among(&mut ours(), &[one(501, ME, ME), one(502, 40, ME)], &[]);
    assert_eq!(found, [501]);
}

/// As if the rules of the sandbox had no effect at all.
#[test]
fn without_a_sandbox_no_program_of_the_user_is_ended() {
    let of_user = [
        // From the Dock, from a terminal that was open before, and from a new one.
        one(600, 1, 1),
        one(601, 40, 601),
        one(602, 601, 601),
        one(603, 600, 603),
        one(604, 603, 603),
        // A service with a session of its own.
        one(605, 1, 605),
    ];
    let mut all = of_user.to_vec();
    all.push(one(501, ME, ME));
    assert_eq!(among(&mut ours(), &all, &[]), [501]);
}

/// The sandbox speaks for it, and nothing against it.
#[test]
fn who_has_left_before_anybody_looked_is_ended_while_the_sandbox_holds() {
    let left = one(700, 1, 700);
    let mut ours = ours();
    assert_eq!(among(&mut ours, &[left], &[600]), [700]);
    let stranger = one(601, 1, 1);
    assert!(among(&mut ours, &[left, stranger], &[600]).is_empty());
    // It doesn't close again.
    assert!(among(&mut ours, &[left], &[600]).is_empty());
}

#[test]
fn a_number_that_somebody_else_got_is_no_longer_ours() {
    let mut ours = ours();
    assert_eq!(among(&mut ours, &[one(501, ME, ME)], &[]), [501]);
    let other = Process {
        start: 8,
        ..one(501, 40, 40)
    };
    assert!(among(&mut ours, &[other], &[]).is_empty());
}
