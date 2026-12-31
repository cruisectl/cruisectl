//! What the engine writes into a pull request of an agent: its title and its description.
//!
//! Colleagues read it, and GitHub acts on it: a name can notify somebody, and a number
//! can close an issue. So whatever comes from a repo, an agent or a story is made harmless:
//!
//! - The title is one line, with a space between `@` and a name.
//! - The template of the repo stays as it is, but it calls nobody. An agent only gives
//!   words for its headings, and these take the place of the hints there.
//! - Of the words of an agent, only paragraphs, lists and code are left. Whatever means
//!   something to GitHub stands in code, where it is shown as it is and does nothing.
//! - Everything else from a repo, such as the lines of a file, stands in code too.
//!
//! A merge can make the description the message of a commit, and there it is plain text.
//! So words that would close an issue there are broken up. A name or a number can still
//! become a link.
//!
//! The logins that cruisectl knows have to be taken out by whoever sends the text. Here,
//! only what looks like some secret is.

mod accepted;
mod code;
mod confidential;
mod keyless;
mod left_out;
mod naming;
mod ours;
mod part;
mod parts;
mod private;
mod proven;
mod quiet;
mod reason;
mod reviewed;
mod said;
mod signature;
mod stricter;
mod summary;
mod template;
mod title;

pub use accepted::accepted;
pub use code::{fits_as_reason, span};
pub(crate) use confidential::lines_without_keys;
pub use confidential::{
    Gaps, HIDDEN, all_code_without_secrets, all_without_secrets, code_without_secrets,
    cut_before_hidden, is_changed, shows_secret, without_names_of_homes, without_secrets,
};
pub use confidential::{Hiding, KnownLogins};
pub use keyless::{names_key, text_without_keys, title_without_keys};
pub use left_out::left_out;
pub use naming::{Naming, name};
pub(in crate::domain) use ours::is_harmless;
pub use ours::{PartFacts, TextBeside, our_part};
pub use part::{
    PartMissing, add_part, describe_anew, hash_around, hash_beside, is_around_old, own_part,
    part_hash, replace_part,
};
pub use parts::has_parts;
pub use private::{Places, Private, StoryNames, UntoldKey, is_two_short_words};
pub use private::{safe_words, without_home};
pub use proven::{Criteria, Proven, proven};
pub use reason::reason;
pub use reviewed::{Reviewed, Shown, count_of, reviewed};
pub use stricter::{stricter, stricter_without_keys};
pub use summary::{
    AgentWords, AppTrial, Count, SecondReview, SummaryFacts, TestsRun, TrialCount, summary,
};
pub use template::{
    Filled, Filling, Section, Template, TemplateAt, choose_template, fill, find_template, headings,
    is_same_heading, summary_heading,
};
pub use title::{TitleStory, title};

// Also for what an AI writes to colleagues.
pub use quiet::calls_nobody;
