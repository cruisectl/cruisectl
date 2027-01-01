# Guide for coding agents

## Commands

```
cargo run -- --demo          # try it, without an account
cargo run -- stop --demo     # end the engine of the demo
cargo nextest run <name>     # run some tests
just lint                    # run Clippy
cargo fmt                    # format the code
just check                   # every gate, before you finish
```

Branch names, PR titles and the other gates are in [CONTRIBUTING.md](CONTRIBUTING.md).

## How it fits together

One program, two processes. The engine in the background owns all state and talks to Jira. The UI only draws and sends actions, so closing it stops nothing. [docs/architecture.md](docs/architecture.md) follows one action through the code, and has the layers and a list of words.

| Part | What it does |
|---|---|
| `src/domain` | Types and rules. No I/O, no clock |
| `src/rules.rs` | Makes `src/domain`, `src/clean.rs` and `src/columns.rs` a crate of its own, `crates/domain` |
| `src/below_engine.rs` | Makes everything that the engine stands on a crate of its own, `crates/services`: the folders below it in [the table of layers](docs/architecture.md#which-part-may-use-which), without the rules |
| `src/window.rs` | Makes `src/ui` a crate of its own, `crates/window`. Its tests in `tests/ui` belong to that |
| `crates/weakened` | Notices when a change weakens the tests or checks. A crate of its own, used as `domain::weakened` |
| `src/engine` | Syncs, applies actions and undoes them |
| `src/protocol` | Messages between the UI and the engine |
| `src/store` | The database: a cache and the action log |
| `src/story_draft` | Templates, and drafts of new stories, changes of stories, comments and logged time, on disk until Jira has them |
| `src/ports` | What we need from Jira, GitHub and agents, as traits |
| `src/jira`, `src/github` | The services behind these traits |
| `src/adf` | The format of long texts in Jira, from and to Markdown |
| `src/http` | What the clients of Jira and GitHub share |
| `src/git` | A branch and a work folder for each story |
| `src/agent` | Lets a coding agent do one step of a story by itself, in the sandbox |
| `src/pty`, `src/terminal` | Programs in terminals, and their screens |
| `src/ai` | Asks an AI program for one answer, such as a draft of a story |
| `src/ready`, `src/replies` | What the AI is asked about a story, and about comments of colleagues |
| `src/problem` | The report about a problem, without anything of the user |
| `src/crash.rs` | The last crash of the window, kept for this report |
| `src/ui` | Screens, keys and mouse |
| `src/running_engine` | What others know about a running engine: its lock, its socket and the end of its log |
| `src/commands` | What each command does, such as `login` |
| `src/config` | The settings file and the setup |
| `src/demo` | The made-up sprint of `--demo` |
| `src/secrets.rs`, `src/clean.rs` | Tokens. Text from outside, made safe for the terminal |
| `src/cli.rs`, `src/paths.rs`, `src/files.rs` | Arguments. Profiles and their folders. Files that only the user can read |
| `src/family.rs`, `src/blocking.rs` | Processes that a program started. Calls that may hang |
| `src/pandoc.rs` | Makes a PowerPoint file of the slides for a demo |
| `src/clock.rs`, `src/columns.rs`, `src/host_names.rs`, `src/service.rs` | Time that passed. The width of a text. Host names, and which addresses belong to the internet. What cruisectl logs in to |

## Rules

- Text from Jira, GitHub, Git or an agent is untrusted. Pass it through `src/clean.rs` before it reaches the terminal, and never run it.
- A token never gets into a file, a log, an error or `Debug`. See `src/secrets.rs`.
- Before a change in Jira, check that nobody else changed the same thing. If that isn't clear, change nothing and say so.
- Never show something we couldn't read as empty or as fine.
- Every action works with a key and with the mouse.
- Messages for users are short, plain and say what to do next.
- The name of a new type says whose it is: `BranchPlace`, not one more `Place`.
- `App` and `State` get no new loose fields. Put what belongs together into a type of its own.
- What is new in the window is no new `impl App`, but a type like `Sprints` in `src/ui/app/sprints.rs`. `tests/app_size.rs` stops `App` from growing.

## Easy to get wrong

- The engine keeps running after the UI closes. Stop it before you try a new build.
- If a message between the UI and the engine changes, a test shows the new `src/protocol/sample.json`. `PROTOCOL` comes from that file, so there is no number to raise. If a message keeps its shape but means something else, no test notices: add a line to `new_meanings` in the test and in the sample.
- `src/domain`, `src/clean.rs` and `src/columns.rs` are a crate of their own. What other parts use of them has to be `pub`, and sample data for the tests of other parts needs `#[cfg(any(test, feature = "testing"))]`.
- Never change an existing migration, add a new one. Old entries of the action log must stay readable.
- Keys are in `src/ui/actions.rs`, and a test compares `docs/keys.md` and `docs/terminals.md` with them.
- The README stays short. Details for users go into `docs/`, without notes that go out of date, such as "this is new" or "only tried on". The rules are in [CONTRIBUTING.md](CONTRIBUTING.md#documentation).
- The ruleset on `main` knows the CI jobs by name. Don't rename them, and add a new one to the `needs` of Quality gate.
- After changes to committing, merging or undoing in `src/git`, run `just crashes`. The usual tests only crash at some of the steps.
- Without bubblewrap, the tests for agents are skipped, not failed. `just sandbox` tells you whether it works.

## Tests

- Write the test first and see it fail. Its name says what happens: `a_change_happens_only_once`.
- Tests never talk to the real Jira or GitHub, never start a real AI program, and never touch the user's settings, keyring or running engine.
- Screens have snapshots. Look at every changed one before you accept it with `cargo insta review`.
- Don't weaken a test or silence a lint to get a green check.

## Leave out

- Plans, notes and reports about your work
- Comments that tell what changed. Say why the code is as it is.
- Real names, email addresses, company data and private paths, also in test data
