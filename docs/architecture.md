# How the code fits together

This page is for people who want to change cruisectl. It follows one action through the program, says which part may use which, and explains the words that the code uses. The folders are listed in [AGENTS.md](../AGENTS.md), and [CONTRIBUTING.md](../CONTRIBUTING.md) says how to build and test.

## Two processes

`cruisectl` starts the UI. If no engine runs, the UI starts one in the background: the same program with the command `engine`. They talk over a socket.

- **The engine** owns everything: the data, the database, the logins, and the terminals of agents. Apart from the commands to log in, only the engine talks to Jira and GitHub.
- **The UI** draws what the engine tells it, and sends what the user wants. When it closes, the engine goes on.

The engine sends the UI a *snapshot*: all that it knows at one moment. Whenever something in it changes, it sends a new one. What is too long for that, such as the changes of a pull request, is only sent while somebody looks at it.

## The way of one action

The user presses `L` on the board, to move a card one column to the right.

In the UI:

1. `src/ui/terminal.rs` reads the key and gives it to the `App`, in `src/ui/app/keys.rs`. The `App` does no I/O and reads no clock: keys and messages go in, effects and a drawn frame come out.
2. `src/ui/keymap.rs` finds the command for the key, here `Cmd::CardRight`. A click ends in the same commands.
3. The open screen, `src/ui/screens/board.rs`, turns the command into an `Action::MoveStory`. All actions are in `src/domain/action.rs`.
4. The `App` gives the action a number and returns it as an effect. `src/ui/link.rs` sends it to the engine, as the message `ToEngine::Act` from `src/protocol.rs`.

In the engine:

5. `src/engine/server/connection.rs` reads the message and calls `Engine::act_for` in `src/engine/core.rs`.
6. `State::begin` in `src/engine/change.rs` checks the action. If the story belongs to somebody else, the engine only sends back a question, and the UI sends the action again after a yes. If another change of the same story is on its way, this one waits.
7. The change is now part of the next snapshot, so the card moves at once, before Jira knows of it.
8. `src/engine/action_log.rs` saves that the change is about to be sent. If that fails, it isn't sent. So after a crash, the engine knows what may have reached Jira.
9. `src/engine/call.rs` calls `move_story` of the trait `Jira` in `src/ports.rs`. In a test or in the demo, something made up stands behind the trait.
10. `src/jira/moves.rs` first reads the story. If its status isn't the one that the user saw, somebody else moved it, and nothing is changed. Otherwise Jira gets the change.

And back:

11. The engine saves the result in the log. If it worked, it remembers the way back for an undo, see `src/engine/undo.rs`. If not, the card goes back, because the change is no longer part of the snapshot. If Jira doesn't answer, the engine first asks Jira what became of the change.
12. The UI gets the new snapshot first and then the outcome, which `src/ui/app/dialogs.rs` shows as a message or a question.

Other ways differ in the middle:

| What | Where | What is different |
|---|---|---|
| Something on GitHub, such as a review or a merge | `src/engine/deeds.rs` | There is no undo. If the answer gets lost, the engine only looks for what became of it, and doesn't send it again by itself |
| A new story, an edit, a comment | `src/engine/create`, `src/engine/edit`, `src/engine/post` | What was typed is on disk before Jira gets it, so that no text is lost |
| An agent that works by itself | `src/engine/works` | The rules in `src/domain/work` say what comes next. The engine saves that, then does it, and tells the rules how it ended |
| A program in a terminal | `src/engine/sessions` | The UI gets the rows of the screen that changed, never what the program writes |

New data comes in without a key: the engine asks Jira, GitHub and the agents again and again, see `src/engine/sync.rs`.

## Which part may use which

From the top to the bottom:

| Layer | Folders | May use |
|---|---|---|
| Start | `src/commands` | Everything |
| Two sides | `src/ui` and `src/engine` | What is below. The two talk only with the messages in `src/protocol.rs` |
| Agents | `src/agent`, `src/ai`, `src/ready`, `src/replies` | `src/git`, `src/pty`, `src/story_draft`, and rules |
| Services and tools | `src/jira`, `src/github`, `src/git`, `src/store`, `src/story_draft`, `src/pty` | Ports and rules |
| Ports | `src/ports` | Rules |
| Rules and types | `src/domain` | Only `src/clean.rs` and `src/columns.rs` |

All layers above the rules may use the helpers, such as `src/files.rs`, `src/paths.rs`, `src/secrets.rs` and the settings in `src/config`.

- `src/domain` does no I/O and reads no clock. Whoever calls it says what time it is.
- The UI uses the engine in one place, `src/ui/client.rs`, to find and start it. It never uses Jira, GitHub, Git or the database.
- The engine reaches Jira and GitHub through the traits in `src/ports`, and Git and agents, when a story is built, through those in `src/engine/works/outside.rs`. So its tests need none of the real ones, which are put in at the start.
- Jira and GitHub know nothing of each other.

This isn't true everywhere yet. Some services use a small thing of the engine or of each other: for example, `src/github/line.rs` uses the engine's list of texts to keep out of the log, and `src/github/issues/one.rs` a text format of Jira. The compiler doesn't notice such a step in the wrong direction. Please don't add any, and if you need something from above, move it down.

## Words

The code uses short, plain words, and many types have the same name in different modules. So look at the path of a type, not only at its name. These words mean something certain:

| Word | Meaning | Where |
|---|---|---|
| Story | An issue of Jira, or one of GitHub | `src/domain/story.rs` |
| Action | A change of the board, such as a move. It can be undone | `src/domain/action.rs` |
| Deed | Something done on GitHub in the user's name. It can't be undone | `src/domain/deed.rs` |
| Errand | A deed, and perhaps one that follows it, with one question for both | `src/domain/deed/errand.rs` |
| Snapshot | All that the engine knows at one moment | `src/domain/snapshot.rs` |
| Subject | What is only read while somebody looks at it | `src/domain/subject.rs` |
| Change | An action on its way to Jira, inside the engine | `src/engine/change.rs` |
| Wish | A change that waits for another one | `src/engine/wish.rs` |
| Outcome | What became of an action, in words for the user | `src/protocol.rs` |
| Port | A trait for something outside, such as Jira | `src/ports.rs` |
| Hands | The traits that change something on GitHub | `src/ports/hands.rs` |
| Run | A run of a pipeline on GitHub | `src/domain/run.rs` |
| Finding | Why a job of a run failed. `AiFinding` is something else: what an AI noticed in a review | `src/domain/finding.rs`, `src/domain/review` |
| Remark | A comment on a pull request. Those in one place are a thread, and all of them the talk | `src/domain/subject/talk.rs` |
| Clean | In `src/clean.rs`, a text that can't harm the terminal. In `src/domain/clean.rs`, a pull request without failed checks, open comments of an AI or conflicts | |
| Session | A program in a terminal: an agent or the user's shell | `src/domain/session.rs` |
| Work | A story that an agent builds by itself, with how far it is | `src/domain/work/state.rs` |
| Step | One thing that is done for a work, such as writing code or opening the pull request | `src/domain/work/step.rs` |
| Ready | Whether a story is clear and small enough for an agent | `src/domain/ready.rs` |
| Store | The database in `src/store`. In `src/git`, a copy of what is at the remote | |
| Work folder | The folder with the files of one story | `src/git/work_folder.rs` |
| Draft | A text that the user hasn't sent yet. For a pull request, the word has the meaning of GitHub | `src/story_draft` |
| Desk | Where drafts and templates are, inside the engine | `src/engine/create/desk.rs` |
| Profile | A set of settings, logins and data of its own | `src/paths.rs` |

## Where to look first

- **A new key:** the command in `src/ui/command.rs`, its key in `src/ui/actions.rs`, then the screen that uses it.
- **Something new from Jira or GitHub:** the type in `src/domain`, the trait in `src/ports`, then the service, the demo in `src/demo`, and the screen.
- **A new message between the UI and the engine:** `src/protocol.rs`. AGENTS.md says what else to do.
- **A new column in the database:** a migration in `src/store/mod.rs`.

Nearly every file begins with a sentence about what it is for. `cargo run -- --demo` runs the program with made-up data, without an account.
