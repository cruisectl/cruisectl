# How the code fits together

This page is for people who want to change cruisectl. It follows one action through the program, says which part may use which, and explains the words that the code uses. The folders are listed in [AGENTS.md](../AGENTS.md), and [CONTRIBUTING.md](../CONTRIBUTING.md) says how to build and test.

## Two processes

`cruisectl` starts the UI. If no engine runs, the UI starts one in the background: the same program with the command `engine`. They talk over a socket.

- **The engine** owns the data, the database, the logins, and the terminals of agents. Apart from the commands to log in, only the engine talks to Jira and GitHub.
- **The UI** draws what the engine tells it, and sends what the user wants. When it closes, the engine goes on. It saves the arrangement of its panes itself, see `crates/window/src/ui/keeper.rs`.

The engine sends the UI a *snapshot*: all that it knows at one moment. Whenever something in it changes, it sends a new one. What is too long for that, such as the changes of a pull request, is only sent while somebody looks at it.

## The way of one action

The user presses `L` on the board, to move a card one column to the right.

In the UI:

1. `crates/window/src/ui/terminal.rs` reads the key and gives it to the `App`, in `crates/window/src/ui/app/keys.rs`. The `App` does no I/O and reads no clock: keys and messages go in, effects and a drawn frame come out.
2. `crates/window/src/ui/keymap.rs` finds the command for the key, here `Cmd::CardRight`. A click on a hint gives the same command.
3. The open screen, `crates/window/src/ui/screens/board.rs`, turns the command into an `Action::MoveStory`. All actions are in `crates/domain/src/domain/action.rs`. Dragging the card with the mouse makes the same action without a command, see `crates/window/src/ui/screens/dragging.rs`.
4. The `App` gives the action a number and returns it as an effect. `crates/window/src/ui/link.rs` sends it to the engine, as the message `ToEngine::Act` from `crates/base/src/protocol.rs`.

In the engine:

5. `src/engine/server/connection.rs` reads the message and calls `Engine::act_for` in `src/engine/core.rs`.
6. `State::begin` in `src/engine/change.rs` checks the action. If the story belongs to somebody else, the engine only sends back a question, and the UI sends the action again after a yes. If another change of the same story is on its way, this one waits.
7. The change is now part of the next snapshot, so the card moves at once, before Jira knows of it.
8. `src/engine/action_log.rs` saves that the change is about to be sent. If that fails, it isn't sent. So after a crash, the engine knows what may have reached Jira.
9. `src/engine/call.rs` calls `move_story` of the trait `Jira` in `crates/base/src/ports.rs`. In a test or in the demo, something made up stands behind the trait.
10. `crates/services/src/jira/moves.rs` first reads the story. If its status isn't the one that the user saw, somebody else moved it, and nothing is changed. The same goes if Jira's workflow has no way to the new status. If it has several, or wants fields filled in, nothing is changed either, and the user gets a question. Otherwise Jira gets the change.

And back:

11. The engine saves the result in the log. If it worked, it remembers the way back for an undo, see `src/engine/undo.rs`. If not, the card goes back, because the change is no longer part of the snapshot. If Jira doesn't answer, the engine first asks Jira what became of the change.
12. The UI gets the new snapshot first and then the outcome, which `crates/window/src/ui/app/dialogs.rs` shows as a message or a question.

Other ways differ in the middle:

| What | Where | What is different |
|---|---|---|
| Something on GitHub, such as a review or a merge | `src/engine/deeds.rs` | There is no undo. If the answer gets lost, the engine only looks for what became of it, and doesn't send it again by itself |
| A new story, an edit, a comment | `src/engine/create`, `src/engine/edit`, `src/engine/post` | What was typed is on disk before Jira gets it, so that no text is lost |
| An agent that works by itself | `src/engine/works` | The rules in `crates/domain/src/domain/work` say what comes next. The engine saves that, then does it, and tells the rules how it ended |
| A program in a terminal | `src/engine/sessions` | The UI gets the rows of the screen that changed, never what the program writes |

New data comes in without a key: the engine asks Jira, GitHub and the agents again and again, see `src/engine/sync.rs`.

## Which part may use which

From the top to the bottom:

| Layer | Folders | May use |
|---|---|---|
| Start | `src/commands` | Everything below |
| Report about a problem | `src/problem` | Everything below |
| UI | `crates/window/src/ui` | Drafts, Settings and tokens, Messages, Screens of programs, Rules and types, Helpers |
| Engine | `src/engine` | Everything below |
| Demo | `crates/demo/src/demo` | Everything below |
| Agents | `crates/agents/src/agent`, `crates/agents/src/ready`, `crates/agents/src/replies` | Questions to an AI, `crates/git/src/git`, Drafts, Web, Settings and tokens, Programs and their sandbox, Rules and types, Helpers |
| Questions to an AI | `crates/agents/src/ai` | `crates/git/src/git`, Drafts, Web, Settings and tokens, Programs and their sandbox, Long texts of Jira, Rules and types, Helpers |
| Services and tools | `crates/services/src/jira`, `crates/services/src/github`, `crates/git/src/git`, `crates/services/src/store` | Web, Ports, Settings and tokens, Long texts of Jira, Rules and types, Helpers |
| Drafts | `crates/base/src/story_draft` | Ports, Settings and tokens, Rules and types, Helpers |
| Web | `crates/base/src/http` | Ports, Settings and tokens, Helpers |
| Ports | `crates/base/src/ports` | Programs and their sandbox, Rules and types, Helpers |
| Settings and tokens | `crates/base/src/config`, `crates/base/src/secrets.rs` | Programs and their sandbox, Rules and types, Helpers |
| Programs and their sandbox | `crates/base/src/pty` | Helpers |
| Long texts of Jira | `crates/base/src/adf` | Rules and types, Helpers |
| Messages | `crates/base/src/protocol.rs` | Screens of programs, Rules and types, Helpers |
| Rules and types | `crates/domain/src/domain` | `crates/domain/src/clean.rs`, `crates/domain/src/columns.rs` |
| Screens of programs | `crates/base/src/terminal` | `crates/domain/src/clean.rs` |
| Helpers | `crates/base/src/blocking.rs`, `crates/domain/src/clean.rs`, `src/cli.rs`, `crates/base/src/clock.rs`, `crates/domain/src/columns.rs`, `crates/base/src/crash.rs`, `crates/base/src/family.rs`, `crates/base/src/files.rs`, `crates/base/src/host_names.rs`, `crates/base/src/pandoc.rs`, `crates/base/src/paths.rs`, `crates/base/src/running_engine`, `crates/base/src/service.rs` | Each other |

These are several crates, so that less has to be built at once:

- `crates/domain` has the rules and types with what they use. `crates/domain/src/domain` also uses `crates/weakened`.
- `crates/base` has what the crates above it share.
- `crates/git` has Git.
- `crates/agents` has the agents and the questions to an AI. It uses `crates/git`.
- `crates/services` has Jira, GitHub and the database. It uses neither Git nor the agents.
- `crates/demo` has the made-up sprint of `--demo`. The tests of the window show it too.
- `crates/window` has the UI. Most of its tests are in `crates/window/tests/ui`.
- `src` has the program itself, with the engine.

Only what fits goes into `crates/base`, or it becomes a place for everything:

- **It belongs there** if several layers need it, whatever service or agent is behind them. Examples are the settings, the tokens, the sandbox, and the messages between the UI and the engine. A test finds what only one layer needs: that stays beside it.
- **It doesn't** if it is a rule, such as what counts as done: that goes into `crates/domain`. Clients of a service, Git and the agents stay in the crates above, even if several parts use them.

A crate uses what is `pub` in those below it by the same names, such as `crate::domain` and `crate::git`. What tests of both sides need is behind the feature `testing`, which only tests turn on.

A test compares the table with the rest of the code, so a new folder needs a place in it. Tests may use more than the table says.

- `crates/domain/src/domain` does no I/O and reads no clock. Whoever calls it says what time it is.
- The UI and the engine talk only with the messages in `crates/base/src/protocol.rs`. The UI uses none of the engine's code. `crates/window/src/ui/client.rs` finds and starts the engine with what `crates/base/src/running_engine` knows about it. The UI never uses Jira, GitHub, Git or the database.
- The engine reaches Jira and GitHub through the traits in `crates/base/src/ports`. When an agent builds a story, it reaches the agent through `StepRunner` in `crates/agents/src/agent/runner.rs`, and Git through `FolderHands` in `src/engine/works/outside.rs`. The words for agents and the search for proofs only look, so they get `Folders` from there. The real ones are put in at the start, so most tests of the engine need none of them. Those in `src/engine/hosting/folders` run the real Git, in folders of their own.
- Jira and GitHub know nothing of each other.
- `crates/demo/src/demo` stands in for Jira, GitHub and the agents. The engine puts it in when it starts.
- An AI program says all about itself in one place: in the constant `ABOUT` beside its code in `crates/agents/src/ai`, and as an agent in `KNOWN` in its folder in `crates/agents/src/agent`. For a new program, add both, name it in `Program` in `crates/agents/src/ai/mod.rs` and in `crates/agents/src/agent/agents.rs`, and put it into the lists of the settings in `crates/base/src/config/check`. The compiler and the tests tell what is missing.

There are exceptions. What a company sets for Codex is in `crates/agents/src/agent`, and `crates/agents/src/ai` uses it from there. The settings and the tokens need each other. `tests/layers.rs` knows these places and finds every new step in the wrong direction. If you need something from above, move it down.

## Words

The code uses short, plain words, and many types have the same name in different modules. So look at the path of a type, not only at its name. These words mean something certain:

| Word | Meaning | Where |
|---|---|---|
| Story | An issue of Jira or, if the settings say so, of GitHub. Both come through the port `Jira`: from `crates/services/src/jira` or from `crates/services/src/github/issues` | `crates/domain/src/domain/story.rs` |
| Action | A change of the board, such as a move. It can be undone | `crates/domain/src/domain/action.rs` |
| Deed | Something done on GitHub in the user's name. It can't be undone | `crates/domain/src/domain/deed.rs` |
| Errand | A deed, and perhaps one that follows it, with one question for both | `crates/domain/src/domain/deed/errand.rs` |
| Snapshot | All that the engine knows at one moment | `crates/domain/src/domain/snapshot.rs` |
| Subject | What is only read while somebody looks at it | `crates/domain/src/domain/subject.rs` |
| Change | An action on its way to Jira, inside the engine | `src/engine/change.rs` |
| Wish | A change that waits for another one | `src/engine/wish.rs` |
| Outcome | What became of an action, in words for the user. The type is `ActionOutcome` | `crates/base/src/protocol.rs` |
| Port | A trait for something outside, such as Jira | `crates/base/src/ports.rs` |
| Hands | The traits that change something on GitHub. `GitHubHands` does what the user wants, such as a merge. `LoopHands` is for what the engine does by itself while an agent builds a story. It has no merge and no approval, so that code for the agent can't even name one | `crates/base/src/ports/github.rs`, `crates/base/src/ports/hands.rs` |
| Run | A run of a pipeline on GitHub | `crates/domain/src/domain/run.rs` |
| Finding | Why a job of a run failed. `AiFinding` is something else: what an AI noticed in a review | `crates/domain/src/domain/finding.rs`, `crates/domain/src/domain/review` |
| Remark | A comment on a pull request. Those in one place are a thread, and all of them the talk | `crates/domain/src/domain/subject/talk.rs` |
| Clean | Of a text: it can't harm the terminal. Of a pull request, see the next word | `crates/domain/src/clean.rs` |
| Cleanliness | Whether a pull request is clean, so without failed checks, open comments of an AI or conflicts | `crates/domain/src/domain/cleanliness.rs` |
| Session | An agent in a terminal. The user's own shell is a `Shell`, in the same file | `crates/domain/src/domain/session.rs` |
| Work | A story that an agent builds by itself, with how far it is | `crates/domain/src/domain/work/state.rs` |
| Step | For a work, one thing that is done, such as writing code or opening the pull request. In the way of an action above, one change of the board, which is one call to Jira | `crates/domain/src/domain/work/step.rs`, `src/engine/board.rs` |
| Ready | Whether a story is clear and small enough for an agent | `crates/domain/src/domain/ready.rs` |
| Store | The database in `crates/services/src/store`. In `crates/git/src/git`, a copy of what is at the remote | |
| Work folder | The folder with the files of one story | `crates/git/src/git/work_folder.rs` |
| Draft | A text that the user hasn't sent yet. For a pull request, the word has the meaning of GitHub | `crates/base/src/story_draft` |
| Desk | Inside the engine, where drafts and templates are. For sessions, the news that wait to be sent to one UI | `src/engine/create/desk.rs`, `src/engine/sessions/desk.rs` |
| Profile | A set of settings, logins and data of its own | `crates/base/src/paths.rs` |

## Where to look first

- **Something new in the window:** a type of its own with its own fields, as `Sprints` in `crates/window/src/ui/app/sprints.rs`. Its functions get what they need from `crates/window/src/ui/app/front.rs`: `Front` to speak with the user and the engine, or `Around`, made with `around!`, if they need the board too. It can't reach the other parts. If it belongs to a screen, `App` lends it that too, as in `crates/window/src/ui/app/reports.rs`.
- **What only the whole window can do,** such as opening another screen: the new type gives it back as a wish. `App` in `crates/window/src/ui/app.rs` only puts the parts together.
- **A new page:** a `Screen` in `crates/window/src/ui/screens`. It says itself what a key is called on it, with `name_of`, and why something isn't possible there, with `why_not`. What stands above a list is drawn by `crates/window/src/ui/screens/above.rs`, and `wrapped` in `crates/window/src/ui/text.rs` puts a text on several lines.
- **A field in a form:** `Fields` in `crates/window/src/ui/forms/fields.rs` has all kinds. A form that draws its own takes the name from `Theme::label` and a text of several lines from `Area::draw` in `crates/window/src/ui/screens/post/area/draw.rs`.
- **A new key:** the command in `crates/window/src/ui/command.rs`, its key in `crates/window/src/ui/actions.rs`, then the screen that uses it. What the last row says about it is a `Hint` from `crates/window/src/ui/app/hints.rs`.
- **A color, a style or a sign:** a name in `crates/window/src/ui/theme.rs` or `crates/window/src/ui/signs.rs`. Tests refuse a color or a sign that a screen makes by itself.
- **Something new from Jira or GitHub:** the type in `crates/domain/src/domain`, the trait in `crates/base/src/ports`, then the service, the demo in `crates/demo/src/demo`, the engine, and the screen. In the engine, `State` keeps it, and `State::snapshot` in `src/engine/state.rs` gives it to the UI. If it is only read while somebody looks at it, it is a `Subject` instead, in `crates/domain/src/domain/subject.rs`. Both change the messages, so the next point holds too.
- **What the window says:** `crates/window/src/ui/notices.rs` has the answers to a key that hold on several pages, and `crates/window/src/ui/screens/words.rs` what stands in a page, such as `just now` or that a file is empty.
- **What a form says when something is missing:** look in `crates/window/src/ui/forms/notices.rs` first, and in `crates/window/src/ui/forms/reason.rs` if the user writes why something can stay as it is.
- **Something new that an AI gets:** `Engine::wait_for_ai` in `src/engine/create/ai/turn.rs`. It checks the settings, the login and earlier promises, asks the user and waits for the turn. After a wait it checks all of that again before anything is sent. It doesn't look for secrets in the texts: the job has to hide them, with `without_secrets` in `crates/domain/src/domain/pr_text/confidential.rs`. For code, implement `Inquiry` in `src/engine/create/ai/inquiry.rs`, which does the same and keeps the answer.
- **A sentence or a text from outside:** `listed` and `either` in `crates/domain/src/domain/sentence.rs` make `a, b and c`, and `one_line` in `crates/domain/src/clean.rs` puts a text on one line. What several parts of the engine answer is in `src/engine/text.rs`, what they and the services both say in `crates/base/src/ports/error.rs`, and what the window says too in `crates/domain/src/domain/told.rs`. A test refuses a second copy of their constants and longer texts. What only the parts of one service or folder share is in its `error.rs` or beside what it is about, such as `crates/agents/src/ai/about.rs` and `crates/agents/src/agent/reasons.rs`.
- **Another agent program:** what protects the user is shared, such as `Version::check` in `crates/agents/src/ai/version.rs` for the versions that somebody has looked at, and `find_bwrap` in `crates/base/src/paths.rs` for the sandbox.
- **A new or changed message between the UI and the engine:** `crates/base/src/protocol.rs`. A test then asks for a new `crates/base/src/protocol/sample.json`, see AGENTS.md.
- **A new way for an agent to fail:** the words are in `crates/agents/src/agent/reasons.rs`, the same for every program. What only one program says stays in its `fault.rs`.
- **A new column in the database:** a migration in `crates/services/src/store/mod.rs`.

Nearly every file begins with a sentence about what it is for. `cargo run -- --demo` runs the program with made-up data, without an account.
