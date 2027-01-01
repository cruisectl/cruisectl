//! The sessions of the sample data, as they are saved.

use uuid::Uuid;

use super::{Program, SavedSession};
use crate::domain::Session;
use crate::domain::samples::{account, at, key, sessions};

pub fn saved_sessions() -> Vec<SavedSession> {
    let agent = Program::Agent {
        agent: "claude".into(),
        story: key(),
        repo: "shop/pay".into(),
    };
    // A shell has no account, so it can't show that one of GitHub is saved.
    let program = |index: usize, of: &Session| {
        let is_shell = index % 2 == 1 && of.account == Some(account());
        if is_shell {
            Program::Shell
        } else {
            agent.clone()
        }
    };
    let saved = |(program, session): (Program, Session)| SavedSession {
        id: Uuid::from_u128(3),
        account: session.account.filter(|_| program != Program::Shell),
        conversation: (program != Program::Shell).then(|| "a1".into()),
        program,
        folder: "/home/alex/pay".into(),
        state: session.state,
        since: at(5),
        notes: vec!["It got no login.".into()],
        open_push: None,
    };
    let rows = sessions().into_iter().enumerate();
    let rows = rows.map(|(index, session)| (program(index, &session), session));
    rows.map(saved).collect()
}
