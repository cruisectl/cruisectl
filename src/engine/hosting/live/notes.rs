//! What the user should know about the agents of an offer before one starts.

use std::collections::BTreeSet;
use std::panic::resume_unwind;
use std::sync::Arc;

use tokio::task::spawn_blocking;

use super::local::add_local_notes;
use crate::agent::live::LiveAgents;
use crate::agent::{goes_on_in_terminal, price_of, receiver_of};
use crate::ai::Program;
use crate::domain::{AgentNote, AgentOffer};

pub(super) async fn add_notes(agents: &Arc<dyn LiveAgents>, offer: &mut AgentOffer) {
    let (asked, seen) = (Arc::clone(agents), offer.clone());
    let looking = spawn_blocking(move || notes(&*asked, &seen));
    // Without notes the form would promise a limit in dollars that may not hold.
    match looking.await {
        Ok(notes) => offer.notes = notes,
        Err(lost) => match lost.try_into_panic() {
            Ok(panic) => resume_unwind(panic),
            // The program is stopping.
            Err(_) => return,
        },
    }
    add_local_notes(agents, offer).await;
}

/// One for each program and model that could get the code.
fn notes(agents: &dyn LiveAgents, offer: &AgentOffer) -> Vec<AgentNote> {
    let mut found = BTreeSet::new();
    for agent in offer.repos.iter().flat_map(|repo| &repo.agents) {
        found.insert((&agent.id, &agent.model));
        if let Ok(alone) = &agent.by_itself {
            found.insert((&agent.id, &alone.model));
            found.insert((&alone.reviewer.id, &alone.reviewer.model));
        }
    }
    let to_allow = offer.agents_to_allow();
    found.extend(to_allow.map(|agent| (&agent.id, &agent.model)));
    let note = |(id, model): (&String, &Option<String>)| {
        let program = Program::named(id)?;
        let name = model.as_deref();
        Some(AgentNote {
            agent: id.clone(),
            model: model.clone(),
            receiver: receiver_of(program, name).map(Into::into),
            price: price_of(program, name),
            goes_on: goes_on_in_terminal(program),
            needs: agents.needs(program, name),
        })
    };
    found.into_iter().filter_map(note).collect()
}

#[cfg(test)]
mod tests {
    use super::super::local::tests::{Nothing, offer_with_three_models};
    use super::*;

    #[test]
    fn each_program_and_model_that_could_get_the_code_has_one_note() {
        let notes = notes(&Nothing, &offer_with_three_models());
        let models: Vec<_> = notes.iter().map(|note| note.model.as_deref()).collect();
        let wanted = ["ollama/alone", "ollama/live", "ollama/second"];
        assert_eq!(models, wanted.map(Some));
    }
}
