//! A branch and a work folder per story, with the Git that is installed.
//!
//! There are four places:
//! - The user's own repo is only read, to link it and to copy what is at the
//!   remote already.
//! - The store has what is at the remote. Only we write to it.
//! - A work folder is a clone for one story that borrows the objects of the
//!   store. Its files come from an agent, but its Git folder is that of the
//!   user, and no agent ever sees it.
//! - An agent gets a Git folder of its own, which its sandbox shows in place of
//!   the other one. Nothing in it is trusted. Git looks at it in a sandbox (see
//!   `inside`), and its commits come over as bytes (see `transfer`).
//!
//! In both, Git gets settings of ours in place of those that are there (see
//! `stand_in`).
//!
//! For the automatic loop, we commit the files of a work folder ourselves (see
//! `commit`) and merge main into its branch (see `merge`, `finish` and `forget`).
//! After that, we compare the solution with what main has changed, and ask if
//! something of it is missing (see `lacking`). Which files belong to a commit is
//! always found out in the same way (see `tree`), and before anything is undone,
//! it is kept under `refs/agent/kept` (see `undo`). Files are only written in one
//! place (see `put`), and those that were replaced are only deleted if Git has
//! them (see `aside`).
//!
//! What stays: whoever runs a program from a work folder, such as its tests,
//! runs what the agent wrote. If someone uses Git inside a repo that an agent
//! has made below, Git obeys the settings of that repo. In the work folder
//! itself, Git is kept out of such repos (see `nested`) and out of submodules
//! (see `submodules`), as they are when `guard` or another action of ours
//! begins. This leaves:
//! - a repo that an agent makes after that, until the next `guard`,
//! - one that a `.gitignore` of the agent brings back, or that is in the place of
//!   a file that Git knows: both are named,
//! - one where the user's next `git pull` puts a new submodule,
//! - submodules after `git sparse-checkout`, until the next action. Those that
//!   the agent's sandbox covered are empty,
//! - a repo in the place of a submodule that wasn't covered: a new one, or one
//!   whose folder was deleted and made anew while the agent ran, which takes
//!   only a checkout of an older commit and back. Even `git status` obeys it
//!   until the next `guard`, which names it as open. After that, only
//!   `git submodule` goes in. So nobody may switch branches in a work folder
//!   while its agent runs.

mod address;
mod agent;
mod agreed_files;
mod aside;
mod besides;
mod blobs;
mod branch;
mod call;
mod came_back;
mod changed_files;
mod changes;
mod changes_now;
mod commit;
mod compare;
mod converted;
mod copy;
mod create;
mod create_commit;
mod deadline;
mod differ;
mod doubts;
mod entries;
mod error;
mod files;
mod files_at;
mod filters;
mod finish;
mod folders;
mod forget;
mod forms;
mod fresh;
mod give_up;
mod given;
mod given_area;
mod half_merge;
mod hunks;
mod import;
mod in_place;
mod inside;
mod joined;
mod keep;
mod kept_out;
mod kept_work;
mod lacking;
mod last_use;
mod layout;
mod leads;
mod line_ends;
mod listing;
mod lock;
mod lost;
mod made_folders;
mod markers;
mod memory;
mod merge;
mod missing;
mod moved;
mod named_changes;
mod nested;
mod newest;
mod not_given;
mod only_there;
mod open_work;
mod originals;
mod own_port;
mod part;
mod place;
mod private;
mod program;
mod push;
mod put;
mod refused;
mod remote;
mod remove;
mod repack;
mod repo;
mod rescue;
mod returned;
mod rules;
mod run;
mod scratch;
mod search;
mod seen;
mod sent;
mod setup;
mod sign;
mod since;
mod sizes;
mod solution;
mod staged;
mod stand_in;
mod state;
mod status;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod stops;
mod store;
mod submodules;
mod swap;
mod switch;
mod taken_out;
mod text_lines;
mod to_send;
mod traces;
mod transfer;
mod trash;
mod tree;
mod undo;
mod user;
mod versions;
mod walk;
mod way;
mod work_folder;
mod worktrees;

#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
#[path = "tests/trapped.rs"]
pub mod trapped;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
#[path = "tests/world.rs"]
pub mod world;

pub use address::Address;
pub use agent::AgentGit;
pub use agreed_files::AgreedFiles;
pub use branch::{NameError, branch_name, check_branch, up_to_key};
pub use changes_now::ChangesNow;
pub use changes_now::MOST_CHANGED;
pub use commit::Committed;
pub use compare::{FileKind, FilePair, FileSide, Text};
pub use copy::Copied;
pub use create::Created;
pub use error::brought_back;
pub use error::{Busy, GitError, Operation, Taken, TooBig};
pub use finish::LostLook;
pub use forget::{ForgottenMerge, StillOpen, Unsettled};
pub use give_up::{GivenUp, Loss};
pub use given::{Given, GivenFile, Harmless, looks_private};
pub use half_merge::{HalfMerge, MergeLook};
pub use import::Imported;
pub use kept_out::{CopyOf, KeptOut};
pub use kept_work::KeptCommit;
pub use listing::Entry as MainFile;
pub use lost::LostCommit;
pub use markers::{ExampleMarks, MarkedFile};
pub use merge::MainMerged;
pub use missing::{LONGEST_LINE, Missing, MissingChange, MissingLines};
pub use moved::Spot;
pub use nested::{Guarded, NestedRepo};
pub use newest::Newest;
pub use not_given::{NotGiven, WhyNot};
pub use only_there::{OnlyThere, OpenFiles};
pub use open_work::OpenWork;
pub use own_port::{ForShell, variables_for_shell};
pub use part::{PartFolder, PartOfChange};
pub(crate) use private::{have_key, is_private};
pub use program::Git;
pub use push::DroppedBranch;
pub use refused::{Doubt, Doubtful, Refused};
pub use remove::{Agreed, Forgotten, Ignored, Kept, Merged};
pub use repo::{Commit, Repo, RepoName};
pub use rescue::Rescued;
pub use search::{Held, IsIn};
pub use setup::{Had, Setup, SetupFiles};
pub use staged::{LeftBehind, StagedFile};
pub use state::{Head, WorkState};
pub use store::Store;
pub use to_send::ToSend;
pub use trash::{TrashList, Trashed, UnreadTrash};
pub use tree::Tree;
pub use undo::Undone;
pub use walk::delete as delete_folder;
pub use work_folder::{WorkFolder, WorkFolders};
