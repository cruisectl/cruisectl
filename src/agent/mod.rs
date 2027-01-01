//! Lets a coding agent do one step of a work while nobody watches: what it is
//! told, and what its program writes about it.
//!
//! What an agent says can end a step, but it never proves that the work is
//! done. Only Git, the tests and GitHub show that.

mod about;
mod account;
mod agents;
mod answer;
mod antigravity;
mod app;
mod claude;
pub(crate) mod codex;
pub mod company;
mod copilot;
mod copy;
mod disks;
mod doing;
mod ending;
mod follow;
mod former;
mod growing;
mod had;
mod home;
mod job;
mod keeper;
mod leak;
mod lines;
pub mod live;
mod login;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod made_up;
mod memory;
mod opencode;
mod owner;
mod passed;
mod plain;
mod prints;
mod program;
mod question;
mod reasons;
mod refusal;
mod results;
mod run;
mod runner;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod samples;
mod seen;
mod start;
mod steps;
mod strange;
mod task;
mod test_run;
#[cfg(test)]
mod tests;
mod typed;
mod used;
mod verdict;
mod watch;
mod words;

pub use agents::{
    agent_programs, check_model, check_program, check_terminal, goes_on_in_terminal, not_alone,
    price_of, receiver_of,
};
pub use app::{AppLog, AppStart, app_script};
pub use ending::{AgentEnd, PriceOf};
pub use home::has_login;
pub use home::login_command;
pub use job::{Rights, StepJob, StepLimits};
pub use leak::LoginValues;
#[cfg(any(test, feature = "testing"))]
pub use opencode::opencode_answer;
pub use opencode::{local_model, quiet_here};
#[cfg(any(test, feature = "testing"))]
pub use passed::names_of_passed;
pub use passed::{Ran, is_unittest_sum, surely_passed, tests_in};
pub use program::Sign;
pub use results::OR_DROP_IT;
pub use run::Runner;
pub use runner::{AgentPlace, News, StepRunner, Tell};
pub use start::Logins;
pub use test_run::{TestEnd, TestStop};
pub use words::start_of;
