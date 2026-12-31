//! The same agents in a terminal as in `live`, in the sandbox of macOS. Nothing here tries to get
//! out.

use super::live;

#[tokio::test]
async fn an_agent_in_a_terminal_gets_its_task_its_login_and_no_secret() {
    live::gets_its_task_its_login_and_no_secret().await;
}

#[tokio::test]
async fn a_program_in_a_terminal_has_no_first_run() {
    live::has_no_first_run().await;
}

#[tokio::test]
async fn a_login_that_a_live_agent_renews_is_kept_while_it_still_runs() {
    live::renews_its_login().await;
}

#[tokio::test]
async fn the_login_of_somebody_else_ends_the_watch_with_the_reason() {
    live::gets_the_login_of_somebody_else().await;
}
