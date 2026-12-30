//! Whole works in a made-up world, with a clock that only moves when all wait.

mod agents;
mod agree_tests;
mod agreed_tests;
mod answer_retry_tests;
mod answer_tests;
mod bot_tests;
mod closing_tests;
mod copilot_tests;
mod corrected_tests;
mod crash_tests;
mod decision_tests;
mod draft_tests;
mod facts_tests;
mod fix_tests;
mod folders;
mod form_tests;
mod github;
mod hand_back_tests;
mod hidden_tests;
mod judged_tests;
mod kept_tests;
mod left_tests;
mod login_tests;
mod look_tests;
mod lost_tests;
mod noted_tests;
mod noticed_tests;
mod old_tests;
mod own_check_tests;
mod page_tests;
mod part_tests;
mod people_tests;
mod pick_tests;
mod planned_review_tests;
mod planned_tests;
mod private_tests;
mod proof_ci_tests;
mod proof_tests;
mod readiness_tests;
mod reason_tests;
mod record_tests;
mod renew_tests;
mod review_tests;
mod reviewed_tests;
mod reword_tests;
mod running_tests;
mod saving_tests;
mod seen_notes_tests;
mod seen_review_tests;
mod seen_trial_tests;
mod settle_tests;
pub(in crate::engine) mod stage;
mod start_tests;
mod story_tests;
pub(in crate::engine) mod team;
mod text_tests;
mod tidy_up_tests;
mod title_tests;
mod together_tests;
mod tried_tests;
mod try_tests;
mod unfinished_tests;
mod user_tests;
pub(in crate::engine) mod world;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use self::stage::*;
use self::team::*;
use self::world::*;
use super::outside::Written;
use super::*;
use crate::agent::{
    AgentEnd, AgentPlace, Rights, StepJob, StepLimits, StepRunner, Tell, TestEnd, TestStop,
};
use crate::ai;
use crate::domain::fixtures;
use crate::domain::noticed::{Noticed, NoticedGap};
use crate::domain::numbers::{
    CleanPoint, Corrected, End, Ending, Model, PrCommit, PrCommits, Stop, StopKind, WorkRecord,
};
use crate::domain::pr_text::{
    Places, accepted, add_part, describe_anew, is_around_old, own_part, part_hash,
};
use crate::domain::proof::{HeadTests, Proposal, WantedFiles};
use crate::domain::weakened::{Agreed, FilePair, SeenChange, Text, WeakChange, WeakKind, Weakened};
use crate::domain::work::*;
use crate::domain::{
    Actor, AiReview, Check, CheckState, Cleanliness, Content, CopilotReview, Deed, Effort,
    Evidence, FailedJob, Failure as WhyFailed, Finding, Gap, Log, LogEntry, Made,
    Need as CheckNeed, OwnAnswer, PartHash, Person, Pr, PrId, PrState as State, Readiness,
    ReadyAnswer, ReadyRecord, RemarkId, RerunWhat, Review, Sha, Source, Subject, Talk,
    Verdict as Said,
};
use crate::git::{branch_name, up_to_key};
use crate::ports::{
    AboutRepo, Found as Sought, GitHub, GitHubAsk, GitHubFetched, LoginProblem, LoopDeed,
    LoopHands, PortError, PrTexts, Sent, other_login,
};
use crate::pty::Network;
use crate::store::{
    Loaded, LostWork, Note, NoteKind, SavedReady, StepLine, StepPart, StepResult, Store,
};
