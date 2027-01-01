//! Types shared by the database, the engine, the socket and the UI.
//!
//! Nothing here does I/O or reads a clock.
//!
//! The database keeps most of these types as JSON. If a change makes old rows
//! unreadable, a migration has to empty the cache, which is only a copy. The
//! action log is never emptied, so [`LogEntry`] must always read old entries.

mod about_pr;
mod account;
mod action;
pub mod agreed;
mod ai_story;
mod attention;
mod checks;
mod cleanliness;
mod closing;
mod code_file;
pub mod code_owners;
mod commented_json;
mod copilot_review;
mod criteria;
mod deed;
mod details;
mod draft;
mod edit;
mod entries;
pub mod folder_changes;
pub mod found_places;
mod given;
mod grouped;
pub mod half_merge;
mod hint;
mod issue_gap;
mod last_look;
mod level;
mod likeness;
mod live;
mod mentions;
mod merging;
pub mod must_say;
mod new_story;
pub mod noticed;
pub mod numbers;
pub mod own_task;
mod plain;
mod post;
mod pr;
mod pr_issues;
pub mod pr_text;
mod private_key;
pub mod proof;
pub mod put_aside;
mod quote;
mod ready;
pub mod replies;
mod repo;
pub mod repo_check;
pub mod report;
pub mod review;
pub mod review_column;
mod rich;
pub mod rule;
mod run;
mod run_index;
mod running;
mod sentence;
mod session;
mod setup_idea;
mod size;
pub mod slides;
mod snapshot;
mod split;
mod spot;
pub mod sprint_name;
mod sprints;
mod story;
pub mod stuck;
mod subject;
pub mod tidy_up;
mod to_review;
mod to_team;
pub mod told;
pub mod trial;
mod unsaved;
mod waiting;
pub mod work;
mod work_time;

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fixtures;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod samples;

pub use self::live::{PushOrder, ToPush};
pub use cruisectl_weakened as weakened;

pub use about_pr::{AboutPr, KnownHints, KnownReplies, KnownSplit};
pub use account::{BoardId, IssueBoard, JiraAccount, StoryService};
pub use account::{cloud_site, github_host, github_project, is_github_repo};
pub use action::{Action, Choice, Exactly, FieldAnswer, FieldAsk, confirmation, sprint_question};
pub use ai_story::{
    AiIdea, AiIdeas, AiNote, AiRequest, AiResult, AiStory, AiTarget, ChecksUnderWay, LONGEST_NOTE,
    MOST_AI_STORIES, MOST_CHECKS, ManyStories,
};
pub use attention::{
    Call, Caller, CallsNow, Cause, Failures, IN_PROGRESS, ItemRef, Kind, Pipeline, Reason,
    WorkItem, WorkList, WorkReason, asks_to_clarify, calls, is_done, is_mergeable, is_unstarted,
    newest_sessions, still_calls, work_list,
};
pub use checks::{Check, CheckState, MORE_CHECKS, Need, Required, Sha, UNREAD_CHECKS, newest};
pub use cleanliness::{
    AiRemark, Answered, Cleanliness, Evidence, Flaw, Gap, JudgedChecks, NextStep, OwnAnswer,
    RemarkId, RemarkKind, Repeat, ResolvedThread, Same, TalkAnswers, cleanliness, settles,
};
pub use closing::closes_nothing;
pub use code_file::{FileWish, FoundFile};
pub use commented_json::plain_json;
pub use copilot_review::{
    CopilotReview, UNREAD_APPROVALS, UNREAD_PR, UNREAD_REVIEWERS, UNREAD_REVIEWS,
};
pub use criteria::{CriteriaReading, criteria, has_definition_of_done, pieces, read_criteria};
pub use deed::{
    Ask, Cancelled, Consent, Deed, DeedId, Doubt, Effort, Ended, Errand, KeptText, Made, MadeItem,
    PartHash, RerunWhat, StartNames, TextAround, TextRef, is_copilot, plain_login, push_first,
    question_about, told_to,
};
pub use details::{
    Attachment, AuthorStanding, IssueAuthor, Linked, RichComment, StoryDetails, Unread,
};
pub use draft::{LineRemark, Near, NotedBranch, NotesOf, ReviewDraft, ReviewKind, SentNote, Side};
pub use edit::{
    Base, Changed, Conflict, ESTIMATE, EditPart, EditStage, HistoryMark, Landed, OpenStory,
    Replaced, SavedChange, StoryChange, StoryValues, TEXT, TITLE, UnsavedEdit, estimate_value,
};
pub use entries::{Entries, valid_line, valid_row};
pub use given::{GivenNote, LinesSince, MOST_GIVEN, notes_in_words};
pub use grouped::grouped;
pub use hint::{
    CriterionHint, HintGap, HintLine, HintPlace, IsThere, NoLines, PutAway, ReviewHints, RiskyPlace,
};
pub use issue_gap::IssueGap;
pub use last_look::{LastLook, SeenCommit};
pub use level::split_level;
pub use likeness::Likeness;
pub use live::{
    AgentAnswer, AgentKind, AgentNote, AgentOffer, AgentRepo, AgentRequest, AgentStart,
    AgentToAllow, AgentYes, Alone, ByItself, CopiedFile, LocalNote, LostStories, OpenWork,
    Preparing, Price, RepoChecks, RepoToAllow, Reviewer, tells_opened, with_provider,
};
pub use mentions::{Mention, MentionPlace, mentions};
pub use merging::{
    MergeBlock, MergeFacts, MergeQueue, MergeState, MergeStatus, ReviewDecision, Rule, merge_state,
};
pub use new_story::{Created, FormField, FormKind, NewStory, StoryForm, cannot_fill_in, is_empty};
pub use own_task::{OwnTask, OwnTaskKind};
pub use plain::{line as plain_line, plain, plain_without_names, row as plain_row};
pub use post::{
    Audience, AudienceKind, Closed, PostAnswer, PostForm, PostInput, PostKind, PostNotice,
    PostPage, PostRequest, PostStage, TypedPost, UnsentPost, WorkDay, readers,
};
pub use pr::{AiReview, Link, Pr, PrId, PrState, RemarkHead, Review, ThreadHead, Verdict};
pub use pr_issues::{PrIssues, issues_in_branch, leading_number};
pub(crate) use private_key::{has_others, start_of_rest};
pub use private_key::{is_long_line, key_edges};
pub use quote::{BAR, CHANGED, in_line, in_quotes, named, quoted};
pub use ready::{
    AskedInJira, Fingerprint, Holds, LeftOut, ReadyAnswer, ReadyBy, ReadyRecord, StoryMark,
    readiness_without_ai,
};
pub use repo::{Repo, RepoRight};
pub use rich::{
    Block, CUT_NOTE, FILE, IMAGE, LINK, Missing, Span, SpanKind, address_beside, is_cut, missing,
    short_address,
};
pub use run::{Job, Run, RunState, StepState};
pub use run_index::{CountedCheck, RunIndex};
pub use sentence::{either, listed};
pub use session::{How, Limit, Session, SessionState, Shell, Wants, Why};
pub use setup_idea::{DevContainer, RepoHead, RepoRoot, SetupAnswer, SetupIdea, SuggestedSetup};
pub use size::{ChangeSize, Generated, HowBig, Most, USUAL_MOST};
pub use snapshot::{
    Actor, Ages, BoardKind, Column, Denied, Limits, LogEntry, Mute, ON_BOARD, Pause, Right,
    Snapshot, Sprint, Stage, list_name, no_connection,
};
pub use split::{
    FEWEST_PARTS, NotKept, PartLines, ProposedPart, ProposedSplit, SplitChange, SplitFile,
    TITLE_OF_PART, Toward, has_enough_files,
};
pub use spot::{Spot, ranked};
pub use sprints::{
    SprintAnswer, SprintContents, SprintFacts, SprintFinish, SprintItem, SprintReport,
    SprintRequest, SprintState, SprintStory, is_same_name,
};
pub use story::{
    Comment, IssueId, IssueParts, Person, Readiness, Status, StatusId, Story, StoryKey,
};
pub use subject::{
    ChangeBody, ChangeKind, Changes, Content, Deployment, Deployments, FailedIn, FailedJob,
    FailedStep, FailedTest, FailedTests, Failure, FileChange, Inputs, Log, MergeMethod, MergePlan,
    MergeWay, NewCommit, NewPr, NewThere, NoJobs, NoLog, Remark, SeenRemark, Shipped, Since,
    Skipped, Subject, Talk, Thread, ThreadId, ThreadKind, ThreadRights, Unsure, Workflow,
    Workflows, is_fence, suggestions,
};
pub use to_review::{ReviewTrip, ToReview, by_itself, left_alone};
pub use to_team::{AboutWork, Left, OpenCheck, Owners, ToTeam, Unproven};
pub use unsaved::{
    DraftDoubt, FoundText, KnownDraft, KnownText, Notice, StoryAnswer, StoryInput, StoryPage,
    StoryRequest, Typing, Unsaved, UnsavedStage, start_of,
};
pub use waiting::{LONGEST_WAIT, too_long_ago};
pub use work_time::{DAY_AND_TIME, running_time, work_minutes, work_start, work_time};

// What the readers of GitHub's texts give.
mod finding;
mod hunk;
mod input;

pub use finding::{FilePlace, Finding, LineKind, LogLine, Source};
pub use hunk::{Hunk, Row, RowKind, with_names};
pub use input::{Given, Input, InputKind};
