# Reference

## Keys

The most important keys. Press `?` in cruisectl for all of them. It begins with how to move and with what is possible on the page you are on.

| Key | What it does |
|---|---|
| `h` or `Left` | Move left |
| `j` or `Down` | Move down |
| `k` or `Up` | Move up |
| `l` or `Right` | Move right |
| `gg` or `Home` | Go to the top |
| `G` or `End` | Go to the bottom |
| `Ctrl+d` or `PgDn` | Half a page down |
| `Ctrl+u` or `PgUp` | Half a page up |
| `Ctrl+f` | A page down |
| `Ctrl+b` | A page up |
| `Ctrl+e` | Scroll down a line |
| `Ctrl+y` | Scroll up a line |
| `Ctrl+Down` or `}` | Next group or paragraph |
| `Ctrl+Up` or `{` | Previous group or paragraph |
| `zz` | Cursor to the middle |
| `Tab` or `gt` | Next tab or screen |
| `Shift+Tab` or `gT` | Previous tab or screen |
| `Ctrl+o` or `Alt+Left` | Back to where you were |
| `Alt+Right` or `Ctrl+i` | Forward again |
| `gn` | Go to what needs you |
| `gw` | Go to My work |
| `gb` | Go to the board |
| `gl` | Go to the backlog |
| `gp` | Go to the pipelines |
| `ga` | Go to the agents |
| `gq` | Go to the queue |
| `go` | Go to the log |
| `Enter` | Open what is chosen |
| `Esc` | Go back |
| `q` | Close what is on top |
| `/` | Filter or search |
| `H` | Card left |
| `L` | Card right |
| `J` | Rank down |
| `K` | Rank up |
| `m` | Move to a column |
| `M` | Move to a sprint |
| `o` | Open in the browser |
| `R` | Reload the story |
| `w` | New story |
| `e` | Edit a story or code |
| `c` | Comment on the story |
| `C` | Answer a comment |
| `E` | Edit comment or check |
| `T` | Log time |
| `B` | Start or end a sprint |
| `S` | Open a shell |
| `W` | See why it is stuck |
| `s` | Start an agent |
| `a` | Approve or accept |
| `x` | Stop or reject |
| `p` | Send or push |
| `r` | Run again or go on |
| `u` | Undo the last change |
| `Q` | Mute notifications |
| `gm` | Open the last news |
| `Space` | Menu to search in |
| `:` | Type a command |
| `?` | Show all keys |

These moves are the same in lists, on the board, in a story, on a page such as a log, in the text of a report and in a terminal while you don't type in it. `Ctrl+Down` goes to the next group of a list, the next column of the board, the next file in the Changes tab and the end of a paragraph elsewhere. `Ctrl+e` and `Ctrl+y` move what you see, and the cursor stays on its row as long as that is in view.

`Space` opens a menu of everything you can do. Type a word, such as `comment` or `browser`, and `Enter` does what is chosen. It also finds words that other programs use, such as `inbox` or `diff`. Each entry names its key or command, and what isn't possible now says why. In a form, in a field and in a terminal, the space stays a space.

After `g`, the last line shows where the next key leads, and you can click it. `Esc` leads back to the screen from before, and to the story that was open there. If a filter or a selection is on, `Esc` ends that first.

`Tab` and `Shift+Tab` go along the names in the first lines and start again at the other end: the screens above a list, the tabs above an open story. `gt` and `gT` do the same, and a number names the place: `3gt` opens the third one. In a story, `h` and `l` go to the tab beside too, and the digit alone is enough. In the Changes, Review and Checks tabs of a story with several pull requests, `h` and `l` go from one pull request to the other instead, and in the Changes tab through the work folders of its agents too.

`Ctrl+o` goes one step back, as `Esc` does, but leaves a filter, a selection or a search on. `Alt+Right` goes forward again, step by step, to the stories, screens and terminals that you came back from, and a story opens where you were reading. The help and pages such as a log don't open again. A number says how many steps. Once you open something else, there is nothing to go forward to.

Many terminals send the same for `Ctrl+i` and `Tab`. There, `Alt+Right` goes forward. If you press `Ctrl+i` or `Tab` right after `Ctrl+o`, the last line tells you so, and nothing else happens until you press it again. In forms, `Ctrl+i` is always `Tab`.

A question lies below what it is about, and each answer says what it does, such as **Merge** or **Not now**. `Up` and `Down` go to an answer and `Enter` gives it. The key at the right gives it at once: `y` does what the question asks about, and `n` doesn't. The cursor never starts on `y`, and `Esc` never means it. If the text is longer than the window, `Down` reads on first, and `y` counts only after the end.

`gn` opens the first story, pull request or run under **Needs you** in My work and says why it is there. Press it again for the next one. `Esc` leads back to where you began. In a pane with a program, the program goes on without its pane, and `Esc` leads to the list of agents.

A number before a key repeats a move: `7j` goes down 7 times, and `7G` or `:7` goes to line 7.

On the board, `/@lena` shows the cards of one person and `/@me` your own. More words after the name search in these cards.

In `:pipelines`, the same shows the runs of their pull requests. Words can name the repo, the workflow and the branch, such as `/api deploy main`. `is:failed`, `is:waiting`, `is:running` and `is:passed` show the runs in that state, and several of them show all that fit one. Cancelled runs and those that passed before today aren't in the list.

The Checks tab says what started each run, for example `push`, `pull request`, `by hand` or `by schedule`. `:pipelines` says so in the details of a run, and in the list if two rows would look the same without it. A running job names the step it is at.

On a run, `r` runs the failed jobs, all of them or a single one again, on the same commit as before, and `x` cancels it. `:run` starts a workflow and asks for what it needs.

On a run that waits for an approval, `a` approves and `x` rejects it. You see the run and its attempt, the commit, who started it and who may approve, and to approve you type the name of the environment. For environments in the setting `quick_environments`, a yes is enough.

Before you answer, you see what is new for the environment: the commits since the last deployment to it that worked, and a warning if commits that are there now would be gone, if a later deployment failed or still runs, or if GitHub calls the last one inactive. `PgDn` shows more commits. If GitHub doesn't tell, it says so. The Checks tab shows the same.

In the Review tab, `c` answers the comment under the cursor, `a` resolves its conversation or opens it again, and `x` rejects a comment of an AI with a reason. The [guide](guide.md#comments-on-a-pull-request) says more. On [what an AI prepared](guide.md#answers-prepared-by-an-ai), `c` opens the form with its draft, and `x` puts it away or brings it back.

On a pull request, `a` approves the code, `x` asks for changes and `p` sends it to the team. In its Changes tab, `c` writes a note on the selected lines, `d` shows only what is new since you last looked, and `e` opens the file in your own [editor](guide.md#the-changes-of-a-pull-request). On a [hint](guide.md#hints-for-a-review) of an AI, `c` turns it into a note and `x` puts it away or brings it back. The guide has [the whole way](guide.md#from-a-branch-to-a-merge).

In a story, `Enter` also opens the link in the selected row, and `Esc` then goes back to the story before.

On a failed run in the Checks tab, `Enter` shows why it failed, with the lines of the log around the message. `Enter` again shows the whole log of the step, where `/` searches. Of a run that isn't over yet, you see the steps that are done. On a run that has begun and didn't fail, `Enter` lists its jobs, and `Enter` on a job shows its log. On these pages, and on those of a proof, of saved work and of a merge that waits, the same keys move and search as everywhere, and `Space`, `:`, `?` and `g` with a letter work too. Keys for the story behind the page say that you have to close it first, with `Esc`.

If cruisectl finds the names of the failed tests in the log, it also says in which other runs the same tests failed. It compares only with runs whose failure it has read since the engine started, so "in none of them" doesn't mean that a test never failed before.

Above an open story stand the way back, its title and its state, and what else needs you. A click on the name before the title leads back. A form over it hides the tabs. In a narrow pane, only the open tab has its name.

The Overview tab begins with what needs you, the next step with its key, and what others do. "Next" instead of "Needs you" means that nobody waits for it. `Enter` on that step does it. On a criterion, `Enter` opens [its proof](#what-shows-that-a-criterion-is-met): the file as the reviewed commit has it, or the log of the check. Without a proof, it goes to the reason.

| Command | What it does |
|---|---|
| `:menu` | Search everything you can do, like `Space` |
| `:work` | What needs you, and what is next |
| `:board` | The board of the sprint, or the whole board if it has no sprints |
| `:backlog` | The sprints and the backlog in order |
| `:pipelines` | Runs of GitHub Actions |
| `:agents` | Coding agents and shells |
| `:queue` | Stories that agents build by themselves |
| `:noticed` | [What agents noticed](#what-agents-noticed) outside of their stories |
| `:numbers` | [How well agents get on](#how-well-agents-get-on) with stories by themselves |
| `:saved` | [Work that was put aside](#saved-work), so that it isn't lost |
| `:why` | [What holds up](guide.md#why-a-story-is-stuck) the story or the pull request, like `W` |
| `:repos` | What your repos lack before agents work in them |
| `:rules` | [Rules](#rules-that-an-ai-suggests) that an AI suggests for your repos, from what reviewers say again and again |
| `:shell` | Open a shell |
| `:run` | Start a workflow of GitHub Actions |
| `:new` | Write a new story |
| `:log-time` | Log time on the story |
| `:unsent` | Comments and time that Jira doesn't have yet, and comments to check |
| `:ai` | Let an AI write a story from the words behind it, or suggest the next ones |
| `:improve` | Let an AI rewrite the story, with the words behind it as your note, or stop that. You see the change before Jira gets it |
| `:hints` | Let an AI look at the changes of the open pull request and say where to look closely, or stop that. Only you see [its hints](guide.md#hints-for-a-review) |
| `:split` | Let an AI say how the open pull request could become several smaller ones, or stop that. Only you see [what it says](guide.md#a-pull-request-that-is-too-big) |
| `:split change` | Move, join, rename or drop these parts and their files. Only you see that |
| `:answers` | Let an AI prepare answers to the comments in your own pull request, or stop that. Only you see [them](guide.md#answers-prepared-by-an-ai), and GitHub gets nothing before you send it |
| `:ready` | Let an AI check whether the story is ready to start, or stop that. With a selection, it checks all of these stories, `:ready sprint` checks the stories of a sprint, and `:ready stop` ends all checks. `:ready yes` and `:ready no` are your own word, and `:ready ask` puts the open questions into a comment |
| `:sprint` | Create, start or complete a sprint |
| `:link` | Choose the story of a pull request |
| `:pr` | Open a pull request |
| `:merge` | Merge a pull request |
| `:log` | Everything you and your agents did |
| `:report` | What was done on each day of the sprint. `:report 2026-12-01 2026-12-14` takes other days |
| `:report save` | Save the open page of the report in a file. `:report save week.csv` names it |
| `:report client` | Leave out agents, commit IDs and names of repos in the report |
| `:report full` | Show everything in the report again |
| `:report text` | Let an AI [turn the open page into sentences](guide.md#a-report-as-text), show them, or stop that |
| `:demo` | Slides about what was finished in the sprint. `:demo 2026-12-01 2026-12-14` takes other days |
| `:demo save` | Save the slides in a file. `:demo save demo.pptx` makes a PowerPoint file, `:demo save demo.md` a text |
| `:demo text` | Let an AI [write what is on the slides](guide.md#slides-for-a-demo), or stop that |
| `:connect` | Close cruisectl and open [the setup](setup.md) of Jira, repos, GitHub and agents; the engine keeps running |
| `:sync` | Get new data now |
| `:mute` | Get no notifications and sounds until you type it again |
| `:settings` | Open your settings file in your editor |
| `:vs` | Split the pane side by side |
| `:sp` | Split the pane above and below |
| `:q` or `:quit` | Close what is on top: the help, a page such as a log, the pane or the story. If nothing is open, close cruisectl |
| `:qa` | Close cruisectl, whatever is open; the engine keeps running |
| `:shutdown` | Stop the engine |

Other words that Vim users know work as well: `:w` saves the report or the slides on the screen, `:wq` and `:x` are `:q` where nothing has to be saved first, `:close` closes without ever ending cruisectl, `:noh` ends a filter, `:u` undoes, `:e` edits, `:term` opens a shell and `:tabnew` a tab of panes.

While you type a line, `Home` or `Ctrl+a` goes to its start and `End` or `Ctrl+e` to its end. In a form that opens your editor with `Ctrl+e`, only `End` does. `Ctrl+w` deletes a word and `Ctrl+u` everything before the cursor.

## Your own keys

Add the keys to your settings file, `~/.config/cruisectl/default.toml`:

```toml
[keys]
half_down = ["ctrl+d", "X"]
undo = ["U"]
go_to_log = ["g h"]
```

A key that you set replaces the default keys of that action. If it is the default key of another action, that action loses it. The help (`?`) then says `no key` if it has none left, and you still find it in the menu and with `:menu`. Two actions of your own can't share a key, and `back` and `command` always need one. For a sequence, put a space between the keys. [This list](../src/ui/actions.rs) has the names of all actions, such as `half_down`, with their default keys. The demo always uses the default keys.

### Keys that other programs take

What you run cruisectl in can keep keys for itself, so they never arrive. These are the ones that are also keys of cruisectl, if you haven't changed the other program:

| Where | Takes | Use instead |
|---|---|---|
| Zellij | `Ctrl+q`, `Ctrl+s`, `Ctrl+n`, `Ctrl+t`, `Ctrl+b`, `Ctrl+o`, `Alt+Left`, `Alt+Right`, `Alt` with `h`, `j`, `k` and `l` | `F12` leaves a terminal, `F2` sends a form, `PgUp` goes half a page up, `Esc` goes back. The menu has **Forward again**. `Ctrl+w` with the same letter goes to another pane. `Ctrl+g` locks Zellij until you press it again, and then every key arrives. |
| A terminal that drops down, such as Guake or Yakuake | `F12` | In Zellij, set another key with `leave_terminal`, such as `f9` |
| tmux | `Ctrl+b` | Press it twice, or use `PgUp` |
| A terminal in a browser | `Ctrl+w`, `Ctrl+t`, `Ctrl+n`, and in Firefox on Linux `Ctrl+q` | Set other keys for the panes, and `leave_terminal`. In a review, click `Ctrl+t` at the top |

For `leave_terminal`, Zellij also leaves you no `Ctrl` with `b`, `g`, `h`, `o` or `p`, and takes several keys with `Alt`. A function key is the safest choice, except `F12` in a terminal that drops down.

cruisectl can't always see that it runs in Zellij: not over SSH from there, and not in a tmux that you started before Zellij. It then shows `Ctrl+q`, so set `leave_terminal = "f12"` yourself.

## Colors and signs

cruisectl uses the colors of your terminal. If the terminal shows at least 256 colors and says how yours look, those that are too pale on your background are mixed with the color of your text until they are easier to read. Some, such as tmux, only say how the text and the background look. There, cruisectl uses its own red, green, magenta and cyan that you can read on your background. cruisectl asks for them when it starts, so start it again after you change the colors. To see no colors, set `NO_COLOR=1`.

| Sign | Plain | Meaning |
|---|---|---|
| `?` | `?` | Asks you |
| `!` | `!` | Look at this |
| `✗` | `x` | Failed |
| `●` | `*` | At work now |
| `○` | `o` | Waits for others or for its turn |
| `✓` | `v` | Done and fine |
| `–` | `-` | Over without a result, such as cancelled |
| `=` | `=` | Paused, can go on |
| `~` | `~` | Not known or not proven |
| `■` | `#` | Selected |
| `❯` | `>` | Under the cursor: your keys act on it |

You get the plain signs in the console of Linux (`TERM=linux`) and with a language setting without UTF-8, such as `LANG=C`.

## The engine

cruisectl starts a background process, the engine, which keeps running when you close the UI. To stop it, type `:shutdown` in the UI, or run:

```
cruisectl stop --demo
```

On a slow disk, the engine can take a while to start. cruisectl waits up to a minute for it and says so. If that isn't enough, the engine goes on starting, so just run cruisectl again.

The engine of the demo also ends on its own, 10 minutes after you close the UI, unless a shell still runs in it. The next demo then starts afresh. Without `--demo`, `cruisectl stop` stops the engine of your own data. If agents or shells are running, it asks you first; in a script, `cruisectl stop --force` ends them without a question.

## Agents that work by themselves

An agent can take a story and work on it by itself. You can also [work with an agent in a terminal](guide.md#an-agent-for-a-story).

Nothing begins by itself: an agent works on a story only after you hand it over. The form of `s` lets you choose whether it works in a terminal with you or by itself. It names the agent that reviews the change and shows how far it goes before it asks you. You can also tell the agent something of your own there, in at most 10,000 characters. What you write for an agent in a terminal comes along, without the instructions of cruisectl, and the other way round, unless you have written something for both. These are the limits, with the values that count if you set none:

```toml
[loop]
agents = 2 # how many work at the same time, for each profile
waiting_prs = 2 # no other story begins while so many pull requests that agents built wait for the team
minutes = 60 # for one step of an agent
turns = 200 # also for one step
hours = 4 # for all steps of a story together
dollars = 20 # for a story, as far as the agent tells its price
million_tokens = 30 # for the parts of a story without a price
```

Codex and Antigravity CLI don't say what they cost, so for them `million_tokens` takes the place of `dollars`. The same is true for a step of another agent that ends before it could tell its price, and for GitHub Copilot CLI if your plan has no AI credits. What has a price only counts for `dollars`. All tokens that go through a model count, also those that it reads again from a cache. They cost less, so the same number can mean very different prices. cruisectl looks at `million_tokens` between two steps, so the last step can go beyond it. If you go on then, the agents get as many again from there.

### Settings of a repo

A repo can have more settings:

```toml
[[repos]]
path = "~/work/web"
agents = ["claude", "codex"] # who may see the code; with several folders of a repo, all have to allow it
agent = "claude" # the one of them that is chosen first when you start an agent; without it, or if it can't start, that is the first one that can
branch = "{type}/{key}-{title}" # the names of new branches, also for agents in a terminal; this is the usual one
plan_checks = true # settle how each acceptance criterion gets checked before a story is built, unless you choose otherwise for one; see below
ask_before_push = true # look at the commits before anything is pushed
setup = "npm ci" # what has to be installed before the tests can run
setup_minutes = 15 # how long that may take, up to 120
copy_files = [".env.test"] # files that Git ignores and the tests need; see "Prepare a repo"
test = "npm test" # what has to pass before anything is committed
start = "npm run dev" # starts the app; with it, an agent tries the app, see "Let an agent try the app"
ready = "http://localhost:$CRUISECTL_PORT/health" # answers once the app is ready; leave it out if the app is no server
try_minutes = 20 # how long setting up, starting and trying the app may take together, from 5 to 120
memory_gb = 8 # how much memory an agent, the setup or the tests may take, with the app that an agent tries; without it, that depends on how much is free, see below
copilot_review = "lite" # or "balanced"; Copilot reviews too, and each review can cost money, so it is off unless you set it
pr_title = "{type}: {title} ({key})" # without it, titles look like the ones that the repo has
pr_template = "docs/pr.md" # only if the repo has several templates or keeps it in an unusual place
public_story = true # tell about the story even if everybody can see the repo; see below
story_key = true # false keeps the key of the story out of branches, commits and pull requests; see below
review_column = "In Review" # the status or the column where stories wait for the team; see the guide
most_lines = 400 # a change with more lines is too big for one pull request; 0 turns this off
```

For `{type}` in `branch`, bugs get `fix`, and most others `feat`. If the repo only takes lowercase names, write `{key:lower}` instead of `{key}`. A title that is too long is cut at a word.

`most_lines` counts the added and the removed lines. Files whose names say that a program has written them don't count: lock files such as `Cargo.lock`, everything that ends with `.min.js`, `.min.css` or `.snap`, and what is in a folder `__snapshots__`. Without `most_lines`, or if your settings can't be read, more than 400 lines are too many. If you have the repo in several folders, the smallest number that you set counts, and `0` only if no folder has another one.

If you have a repo in several folders, `branch`, `setup`, `setup_minutes`, `copy_files`, `test`, `start`, `ready`, `try_minutes`, `memory_gb`, `tools`, `package_servers`, `local_port`, `pr_title` and `pr_template` count from the folder with the project of the story in `jira_projects`, or else from the first one. If the folder with that project is missing, for example because its disk isn't connected, nothing goes on with the settings of another one: cruisectl says which folder is missing. For that, give each of these folders `github`: without it, one that is missing doesn't count. Agents, a review by Copilot and `public_story` count only if all of these folders allow them, and one `ask_before_push` or `story_key = false` is enough. Checks are planned unless all of them have `plan_checks = false`. An `agent` counts for all of them. If they name different ones, none is preferred, and cruisectl says so before you start an agent. The branches and work folders of all its stories belong to the first one.

### The check, the plan and the build

Before anything is planned, cruisectl checks whether the story is ready: clear enough, with criteria that can be tested, and small enough for one pull request. What it can tell by itself, such as missing criteria, costs nothing. Otherwise an agent reads the story with its comments, sees the names of its files and its linked stories, and looks at the code. It can't change anything, and it doesn't get what you told the agent. If the story isn't ready, or if nobody can tell, cruisectl asks you and shows the reason and the open questions. Answer the agent, change the story and check again, or go on anyway. Whoever plans the story then hears the questions together with your answer. The result is kept until something about the story changes, also a comment, a file or a linked story. Until then, handing the story over to the same repo again costs nothing. If an agent couldn't finish the check, you can also check again, which costs something each time. If the text of a story that was ready changes before it's planned, it's checked again. If you went on although the story wasn't ready, only a change of the story itself brings the question back. The check counts for the time and money of the story and gets a quarter of both at most. If that isn't enough, cruisectl asks you. It also names the files that matter for the story. The agent that plans gets those that exist, so that it doesn't search the whole repo again. If the checks of the plan are reviewed, the second agent gets the files that the plan names, or the earlier ones if it names none. Once the story or the commit has changed, the list doesn't count any more.

After that, an agent reads the code and writes a plan, then it builds the story. If it can't go on without you, it asks. If an agent stops while it builds or repairs, without having changed a file or said what it needs, cruisectl sends it on once by itself, in the same conversation. If it stops like that again, cruisectl asks you. The agent gets the story, the files `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` from the main branch of the repo and what you have written to it. What you told it when you handed the story over goes to the plan, the build and each repair, also after a restart, and counts more than the story where the two differ. The second agent, which reviews the change, doesn't get it and judges by the story. Neither of them gets the comments or the attachments of the story. Before each of these steps, cruisectl reads the story again and looks whether your settings still allow the agent. If the story has changed, the agent hears that, and also that its plan is older. An agent gets no more time and money than what is left for the story. If one breaks off by itself without telling what it has cost, `dollars` can't count it, so cruisectl asks you before it tries again. If the engine was stopped or has crashed meanwhile, the work goes on without that question.

If the story has two or more acceptance criteria, the plan also says how each of them can be checked: with a test, with a run of a pipeline, or by somebody who looks at it in the app. Before anything is built, the second agent reads that once, with the story, the plan and the code. It can only read, and it says why a check isn't enough. The agent that plans then answers once: it takes another check, which nobody reads again, or keeps its own and says why. If the plan has no check for a criterion, the others still count. If something is still open, cruisectl asks you once and shows what each of the two says. Go on to take the checks of the agent that builds, or say what you want instead: it makes a check of your words, and nobody discusses it again. It has to keep the checks that you don't mention. Whoever builds or repairs the story gets the list. If criteria are added or changed in Jira before an agent begins to build, the story is planned once more and they get a check too. The others keep theirs. After that, a new criterion gets none by itself. This reading counts for the time and money of the story. If one of the two agents fails at this, cruisectl asks you: have it done again, or go on and decide about the checks yourself. If the agent only lacks its login, has reached its usage limit or its service doesn't answer, going on tries it again.

For a small story, this can take longer than it helps. When you hand one over, choose `by itself, without planned checks` at `Works` in the form: then the plan names no checks, and the second agent reads the story only once it is built. If a repo has mostly small stories, set `plan_checks = false`, and the form begins without it there. You can still choose it for one story.

### The tests

After the build, cruisectl runs your `test` command in a copy of the files. The copy has only what a commit would have, so files that Git ignores aren't there, such as installed packages or the output of a build. [Prepare a repo](#prepare-a-repo) says how the tests get what they need. Submodules are empty. The copy has a Git folder of its own, in which all files are staged. What tests commit there is never pushed.

Tests and agents, also those in a terminal, don't see your home folder. A program that is installed there, such as `cargo` from rustup or `node` from nvm, can only run if you name its folders for the repo:

```toml
[[repos]]
path = "~/work/web"
tools = ["~/.cargo/bin", "~/.rustup"] # or "~/.nvm/versions/node/v22.12.0"
```

They can read these folders and run what is in there, but change nothing. If one is a `bin` folder or has one, its programs come before those of the system. A folder that is in your `PATH` already keeps its place there. If it has links to programs elsewhere, as `~/.local/bin` often does, name the folder to which they lead as well. Whatever is in such a folder can also reach the service of the AI, so name only folders with programs. cruisectl refuses those that are known to hold logins, such as `~/.cargo` or `~/.ssh`, but it doesn't know all of them. Programs of the whole system need no setting.

If the tests fail, the agent gets their output and tries to repair the code. If the reason isn't in the code, such as a program that is missing or a server that isn't allowed, the agent is told to change nothing and to say what is missing, and cruisectl asks you. It also asks after the third failed run in a row. Once you have installed or allowed what is missing, go on: the tests run again before another agent gets to work. Nothing is committed before the tests pass, and then with a message of cruisectl. All changes in the work folder are committed, also your own, except for files that Git ignores. If the agent commits by itself, only its files count, not its commits. If it leaves something in a Git stash, cruisectl asks you once. Go on without it, or get it first: in the work folder of the story, run `git fetch <folder> refs/stash` and then `git stash apply FETCH_HEAD`, where `<folder>` is the newest one for this story in `git/old` of your data folder. Run no other Git command there: the agent could write the settings of that folder, and Git starts programs that they name. Without a `test` command, nobody tests the files, and the story goes on without it.

### Memory

Where systemd runs for your user, an agent that works by itself, a setup and a run of the tests may each take half of the memory of your computer, and none of them can use swap. If more is free when it starts, an agent that writes or tries the app, a setup and a run of the tests may take up to five eighths and leaves an eighth free, because a large build can need more than the half. An agent with a model of Ollama never gets more than the half by itself, since the model needs memory too. All of them together never take more than three quarters, so that you can still work, whatever you write as `memory_gb` for a repo. So if one takes much, less is left for the others that run at the same time, and if you start something large yourself, your computer can still run short of memory. A lower `memory_gb` avoids both, and with a higher one, a single run gets up to three quarters. On a few computers systemd can only limit each of them, but not all together. There, `memory_gb` can only lower the half, and two at once can take all of the memory. An agent that runs programs is told its limit before it starts, because they show it the memory of the whole computer. If the limit is reached, Linux ends one of their programs. That often looks like code that doesn't compile. So cruisectl looks for it: if it happened during failed tests or a setup, no agent tries to repair anything, and cruisectl asks you and names the limit. Go on to run it again. The same goes for an app that didn't start for that, and for an agent that tried the app and saw something fail. If it happened while another agent worked, that agent goes on, and the Agent tab says so. If Linux ended the agent itself, its step has failed, and the question about it names the memory. No agent starts again by itself after that. Some desktops, such as those of Ubuntu and Fedora, also end a whole run by themselves if programs wait too long for memory. That can be because too much runs on your computer, or because the run has reached its own limit. If cruisectl can't tell which, it names both. Older versions of systemd, such as that of Ubuntu 22.04, don't say that they did it, and then it looks like a failure of the run itself. Without systemd nothing limits the memory, and the Agent tab says that too.

Large Rust repos can need even more than that, because Cargo compiles and links as many programs at once as your processor has cores. If you can't give more, let it do fewer at a time, for example with `test = "CARGO_BUILD_JOBS=2 cargo test"`. The agent builds too: for that, put `jobs = 2` under `[build]` in `.cargo/config.toml` of the repo.

### The pull request

After the tests, cruisectl pushes the branch and opens a pull request, always as a draft and without asking anybody for a review:

- It never pushes to the main branch, never with force and never over a commit of somebody else. It also stops if you are logged in to GitHub as somebody else than when the story began. Git has a login of its own, which cruisectl can't compare. Without the right `workflow`, Git can't push changes of workflows, and cruisectl shows the command that adds it.
- If you have opened one for the branch already, cruisectl takes that one and only adds its own part below your words. If it was closed, or is of somebody else, cruisectl asks. If the repo allows no drafts, cruisectl opens none and asks.
- The title is the one of the story in the form that you set or that the repo uses. For `{type}`, the type of the story on your board counts, or the one that it had when you handed it over if it has left the board. The commits have the same. If GitHub can't be reached when something is committed, the commit tells nothing about the story, as in a public repo.
- If a check refuses this title, cruisectl changes it once, for example from "Pay by card" to "feat: pay by card", and no agent hears of it. It knows such a check by its name, such as "PR title", or by its first error if that quotes the whole title. cruisectl leaves the title as it is and asks you if the check refuses the new one too, if it failed for another reason or ran out of time, if you have set `pr_title`, if somebody else has changed the title, or if the pull request is ready for review by then.
- The template of the repo comes first. The agent writes something below its headings, but ticks no boxes. What it says about the change goes below the first heading that asks for a summary, such as "Summary" or "Description". Where it has written something, the hints of the template go, such as `<!-- What changes? -->`. A comment that may be for a tool stays. A paragraph with which an agent program signs its work is left out, unless it is the answer to a question of the template about AI. After a repair, cruisectl puts the agent's new words there, unless somebody has changed anything outside of cruisectl's part, such as a box: then all of that stays as it is. If the agent has newer words for it, the part of cruisectl says that the text around it can be about an older commit. Once somebody has put the old text back, new words go in there again. Below it is the part of cruisectl: who wrote the change, whether the tests passed, which weakened checks you have accepted and why, what shows that each acceptance criterion is met, what the second agent has found and what became of it, with your reason if you left a finding, how many criteria [work in the running app](#let-an-agent-try-the-app), and what the first agent says about the change, if that doesn't stand above already. Secrets that cruisectl knows, your home folder and the work folder are taken out.
- The part of cruisectl stands between two marks that you see when you edit the description. If somebody changes that part or deletes it, cruisectl changes nothing in the description any more.

### What the pull request says about the story

If everybody can see the repo, or GitHub doesn't say, the story stays private: its texts and its address are in no title, text, commit or name of a branch. The title is one of the agent then, in the form that you set but without the key. Only the key of the story is in the name of the branch and in the part of cruisectl, unless you set `story_key = false`. cruisectl takes the title, the criteria, the sentences of the description, the titles of subtasks and linked stories and the address out of what the first agent says, also if they are hidden in the signs of Markdown. What you have told the agent yourself is treated the same way. It also looks for their parts, for example without a label such as `AC1:` in front, so a few usual words can be missing in the text. Only titles of subtasks and linked stories such as "Unit tests", with two short words, stay. If somebody could still read them there, or six words of the story in a row, it leaves the words of the agent out. It can't notice if the agent tells the story in other words. Of the second agent, only the places of its findings and what became of them are shown, without its words and without the reasons that anybody gave. The criteria have only their numbers, and a test, a line or a check is only named if it shows that the criterion is met. If you want colleagues to read about the story, set `public_story` in all folders of the repo.

If others shouldn't see the keys of your stories, for example because your Jira is private, set `story_key = false`. cruisectl then leaves the key out of the branch, the commits, and the title and text of the pull request, also in a private repo. `branch` and `pr_title` can't have `{key}` in them then, and without `branch`, a branch is called `{type}/{title}`. A short code always comes after the title, as in `feat/pay-by-card-3f2a`, because two stories can have the same one. If the title of the story has to stay private too, or if a branch can't have its letters, only a longer code is there, as in `feat/change-1a2b3c4d`. The keys of other stories in the same project go too. An agent that works by itself is told to write no key into the code, but cruisectl doesn't look for one there, so look at the change. Branches and commits that are there already keep their names, so set this before you hand over the story. cruisectl still knows which story the pull request belongs to, as long as the story is in `:queue`. After that, and in the cruisectl of a colleague, nothing connects the two, so choose the story with `:link`. An agent in a terminal isn't told, and writes its commits by itself, so look at those before you push them. `:pr` then proposes a title and a text without the key.

### Names in the commits

Commits carry the name and email address that the settings of Git say for your own folder of the repo, also if you set them only there or with `includeIf`. Variables such as `GIT_AUTHOR_EMAIL` don't count, for agents neither. The form before the start shows the names, and everybody who can see the repo can read them. If cruisectl can't read the settings of that folder, it commits nothing.

- To use another address for one story, run `git config user.email` in its work folder. If cruisectl makes that folder anew within two weeks, the new one keeps the address. If it can't read what it has put aside, it makes no new folder and says so.
- If you commit in a work folder yourself, Git looks only at the settings of that folder and at your general ones. So set the address there too if the repo has one of its own.
- If a repo has several folders in your settings, the first one counts for every story.
- cruisectl looks the names up again for each of its commits. So a change of your settings counts at once, and with `includeIf "onbranch:…"` it matters which branch you have checked out in your own folder at that moment.
- An agent that commits itself keeps the names from its start. If you correct them, start it again. Without a name or an address, its Git refuses to commit.
- With `commit.gpgSign`, cruisectl signs with the key and the program from your general settings. If the repo or the work folder names another key, format or program, the commits have no signature.

Agents in a terminal get branches with the same names. If the last one worked on a branch with another name, which can have the title in it, the next one goes on there in a terminal, but no agent does by itself: it would push that name.

### Follow the work and take part

`:queue` lists the stories that agents build by themselves: which one needs you, which ones are at work, and which ones wait to begin, in their order. `J` and `K` change that order. `Enter` opens a story on its Agent tab. If the agent asks you something, your answers stand below the question with their keys, the likeliest first. `Enter` or a double click gives the one under the cursor. If more than one agent has worked on the story, only the last line of the window has them. While a step runs, you see how long it has run and how long it may take, what the agent does, and when it last gave a sign. OpenCode only tells of a tool once that has ended, so until then you read "thinks or uses a tool". Not every program says during a step how much it has used. Then you see that when the step ends. You also see what the agent asks, the last run of the tests with what they couldn't reach, the steps with their time and price and what you should know about them, such as a description that somebody else has changed, what you told the agent, the plan and where its work folder is. A bar stands before each line that an agent or another program wrote. If an agent had to settle something in a step, the step says what it was about, and how many of the comments and findings the agent says it has fixed or rejected. When its rounds are used up or don't help any more, the last five of these tries stand right below the question. A story that has ended says what it has left behind, such as changes that nobody has committed.

### What shows that a criterion is met

The Overview tab of such a story shows in one row how far it is, from the plan to the merge. A `✗` there means that something failed and the story went on all the same, and a `~` that cruisectl doesn't know whether that step is done, for example because no command for the tests is set. Below it, each acceptance criterion has one row with what shows it. The tab ends with the whole proof for each one: a test, a line of the change or a check. Those without one come first, with the reason, and then those that the second agent still disputes. The second agent only names the proofs. cruisectl compares them with the reviewed commit, with its own run of the tests on exactly these files and with what CI says:

- A test counts if the commit has it and a run names it as passed. A skipped test is no proof, and neither is a green run that names no tests. Python's unittest names them only with `-v`, as in `test = "python3 -m unittest -v -b"`. The `-b` keeps what a test prints away from its result, which else can't be read. It doesn't help if the test starts another program that prints something. For Django, it is `-v 2`.
- If a job of CI or the run here names it as failed, it doesn't count, even if it passed elsewhere. As long as cruisectl can't read the log of a job that failed or was cancelled, no test counts, since any of them may have failed there. A job that was cancelled before it began has no log, so start it again.
- Of a very long log of CI, cruisectl reads only the end. A test that passed there is no proof then, since the rest can say something else about it. If a job of yours runs many thousands of tests, set `test` for the repo, so that the run here can show them.
- If a test counts and something else is open, such as a job that was cancelled halfway or a log that names no failed test, a sentence below it says so.
- If a line of a log can also be about another test, it counts for none of them. A test in a script whose name another tool prints with a `✓` can't be told apart from it.
- After a new commit, or if somebody changes the text of a criterion, there is no proof until the next review.
- If something couldn't be read, it says so. `Nothing to open` means that no file or log is known.

The pull request says the same for colleagues, as its text is written when nothing is left to do for the agent: for each criterion what shows it and where that was seen, those without a proof first. It says what cruisectl saw at that moment, so a check that runs again later changes nothing there. If the criteria of the story change after that, cruisectl writes this anew, but doesn't start another review. If Jira doesn't answer, the text is about the criteria that the second agent had, and cruisectl writes it anew once Jira answers. Once the pull request is ready for review, it leaves the text alone. Tests, files and checks have the names that everybody can see on GitHub, also in a public repo. If such a name has something private in it, such as a secret, only the kind and the place are there.

If checks were planned before the build, each criterion in the Overview tab also shows its check and who agreed to it. A proof of another kind, or a run with another name, still counts, but it stands there as `Not as agreed` with a `!`, so that you look at it. A test in another file is only mentioned. If the second agent named the proof without knowing the check, for example because you changed the check later, the proof gets a `!` too, because nobody has compared the two. If the check is to look at something in the app, no agent can prove it: cruisectl asks you to look, whatever the second agent names. A check that an agent named after your answer or after an objection was read by nobody else before the build, so cruisectl calls it planned, not agreed. Press `E` on a criterion, in the list or below, to say yourself how to check it. The pull request doesn't mention the planned checks. To review the change, the second agent gets these checks too, also those that an agent made of your answer. It is told to name the planned proof if it is there and shows enough, and otherwise to say what is wrong with it.

A proof only says that this test passed. Whether it tests the right thing, you have to judge.

### Keys for this work

| Key | What it does there |
|---|---|
| `a` | Go on after a question, on the Agent tab. It shows the whole question first. After a pause it also works in `:queue`. If you have logged in to GitHub as somebody else since the story was handed over, it asks whether the work goes on as that login. If the agent has weakened a check, two agents can't agree, the agent did nothing about a note of yours, or the title or the description of the pull request is wrong, it opens the page where you decide |
| `r` | Check the story again while cruisectl asks whether it is ready, or have an agent try again that failed at the planned checks, on the Agent tab. Otherwise, have Copilot asked again. Both after a question |
| `A` | Go on without Copilot in this story, after a question |
| `O` | Call it good enough. Once the rounds are used up and an agent still finds something important, you see all of that and can leave it as it is. What is less important needs no answer, the pull request names it anyway. You can change the reason, which others can read in the pull request |
| `p` | Send the pull request to the team, also from `:queue` |
| `C` | Tell the agent what to do, on the Agent tab, when it asks something or has finished. Your notes on lines go along. `PgDn` and `PgUp` move a long question. An agent in a terminal [gets only your notes](guide.md#notes-for-the-agent). It also works in the Changes tab, beside the work folder of the agent |
| `P` | Pause the work, also before it has begun. A step that runs is cut short, and `a` lets the work go on |
| `t` | Take over by hand, or hand the work back, each after a question |
| `S` | Open a shell in the work folder that you have taken over, on the Agent tab |
| `x` | Drop the work. It first shows what is only on this computer. The agent stops for good, and its branch and its work folder stay. On a story that has ended, it takes the agent's work off the list, after a question that names what was only on your computer and where the work folder is. If something was left behind, open the story first |

After you have taken over, the agent does nothing more, and you can change, commit and test what you like in its work folder. Add commits if you like, but don't amend, rebase or remove those that are there: cruisectl doesn't take a rewritten branch back. The Agent tab shows where that is, and says so if the last step is still ending, or if cruisectl was merging the main branch and has left marks of a conflict. Before you hand the work back, save and close what you have open there. cruisectl then tests all that is in the folder, commits what isn't committed yet, and goes on from there: it looks for weakened checks, also in what you have changed, pushes and has the change reviewed. The agent doesn't go on with its plan, so finish what is missing first, or tell the agent with `C` once it has nothing left to do. If you took over before an agent had begun there, the setup runs first, and then an agent plans and builds the story with what is in the folder. Files that look like a key or a login are left out of the commit, and the tests don't see them either. A new file over 5 MB is never committed by itself. In the middle of a rebase, a merge or something else that Git has begun, or while a terminal is still open in the folder, cruisectl doesn't take the work back. Finish that first.

### Weakened checks

Before a push, cruisectl looks whether the agent has weakened a check: a test that is gone or skipped, a lint rule that is off, or a change to a file that decides what is checked, such as a workflow, or a `build.rs`, which Cargo runs before the tests. A file also counts if a workflow, a script of the checks or your command for the tests names it, its folder, or a file with the same name. It can be a part of the check, or just what is checked, so the page says where that name is. If cruisectl finds one of these changes, nothing is pushed, and it asks you. It can't find everything. On the Agent tab, `a` opens a page that shows each of these changes, with the texts before and after. `→` and `←` go from one to the next, and `PgDn` and `PgUp` move a long one. Hidden characters are shown with a name, such as `<U+200B>`. If a change is too large to show all of it, the page says so, because your yes counts for the rest too. `a` accepts it, and then the next one comes. You have to read it to its end and write why, in at most 300 characters, and others can read that in the pull request. `x` has all of them undone. An accepted change isn't asked about again, but another one at the same place is.

Other pull requests that change a file below `.github` are `not proven`, because that change can weaken the checks and nobody has judged it. For the commit that the agent has pushed, this look and your answers count instead. It is `not proven` again while the agent has a newer commit that isn't pushed yet, if somebody else pushes, or if the pull request goes to another branch than the main one. The look says nothing about changes that it takes for harmless: ordinary comments, the same content written in another way, a newer version of an action, a higher limit for coverage, new or newer packages in a manifest such as `package.json`, and templates for issues and pull requests.

### The review

After the commit is pushed, a second agent reviews it. If your settings allow another program than the one that wrote the code, that one does it, otherwise the same one. You can also choose it yourself, for example with `reviewer = "claude"` in the repo. `"copilot"` there means the one on GitHub, which doesn't replace this review. GitHub Copilot CLI only reviews what it wrote itself, if your settings allow no other program. The program that reviews needs a login for agents too. If you don't want to log in there, name the other one as the `reviewer`. The reviewer always starts a new conversation and hears neither the plan nor what the first agent says about its work. It only reads, in a copy of the pushed commit that is deleted afterwards. It gets the story, the changes, the title and the description of the pull request, the result of the tests, and what earlier reviews have found, with what was said about it. The changes of very large files are left out and named, so that it reads the files themselves. If its answer isn't complete, cruisectl asks for the review once more, and then you. If only its word about the description lacks a reason, the findings count all the same, and the pull request says that nobody is sure about the description. If GitHub gives no answer before the review begins, cruisectl looks again every few minutes, lets other stories go on meanwhile, and asks you after about an hour.

With `copilot_review`, cruisectl also asks Copilot on GitHub for a review of every commit that it pushes, and waits for it before it calls the pull request ready. If a repo has several folders, all have to set it, and the cheapest one counts. The form that hands a story over and the Agent tab say whether Copilot is asked. To switch it off, remove the line from your settings, or press `A` for one story. What was asked before can still cost money, and its comments still count.

- Each commit gets one request. A second one goes out only if Copilot says that it met an error, or if you want it with `r`. If its review doesn't show that it has read the change, cruisectl asks you what to do and sends nothing by itself. If somebody else has asked for the review already, or Copilot is at it, cruisectl waits for that first.
- If GitHub refuses the request because you have no quota left or Copilot isn't switched on, Copilot isn't asked any more for this story, until you press `r`. If Copilot takes it and only says in its review that it couldn't do it, this commit gets no review, and the next one asks again. You can have it asked again for this one with `r`. If GitHub is only busy, cruisectl asks a few more times, with at least ten minutes in between. If it doesn't say why, or gives a reason that cruisectl doesn't know, one more request goes out. After that, this commit gets none any more, but the next one does.
- If no review comes, the work goes on with the one of the second agent. The Agent tab says why, and the pull request says that Copilot hasn't reviewed it. If the review comes later after all, cruisectl takes that back.
- If GitHub's answer to a request gets lost, cruisectl looks for the request and doesn't send it again. If it can't find out, it asks you.

The first review reads the whole change. Each later one looks at the earlier findings and at what has changed since, so that the reviews come to an end. It reads the whole change again if the title, the description or the criteria of the story have changed, or if cruisectl can't tell what has changed since.

A finding is important if a criterion isn't met, if a user or a colleague would notice it, if somebody can lose data or money or can see or do what they may not, if a test only pretends, or if the title or the description of the pull request is wrong or leaves out something important. The reviewer decides that by this rule.

If something is still open once the rounds are used up, cruisectl asks you. You can let the agent go on, tell it what to do, or press `O` on the Agent tab to call it good enough. Then no agent works on these findings any more, and the pull request names them with your reason.

The first agent has to fix the important findings, or say why one is wrong. Then the reviewer looks at that reason. If it doesn't agree, you decide. On the Agent tab, `a` opens the same page, which shows what each of the two says: `x` has the finding fixed, and `a` leaves it for a reason of at most 300 characters, which others can read in the pull request. The work goes on once you have decided all of them. Your decision counts more than what any agent says about it. An agent can't settle a finding by itself.

All that the reviewer has found is on the Review tab, above the comments from GitHub, with what became of it: what is open first, then in one row each what is fixed, taken back or left by you. `Enter` shows all of a finding or folds it. Nobody can answer there, since GitHub has these findings only as a summary in the text of the pull request.

The reviewer also names what the pull request changes although neither the story nor one of its criteria needs it, so that it stays small enough to review. This counts as less important: no agent starts for it alone. If there is something else to fix, the first agent also takes these parts out, or says what needs them. Once you have told it something after handing the story over, or have taken the work over, it doesn't hear of them any more, since it could take out what you wanted. The question of `p` names the first five that are left, and counts the others.

### Conflicts with the main branch

If the pull request conflicts with the main branch, cruisectl merges the main branch into it, and the same agent solves the conflict. Before the merge is committed, cruisectl looks whether it lacks something that the main branch has changed. If so, the agent hears what, at most twice, and puts it back or says why the merge is right without it. Once you have gone on after a question or have handed the work back, it hears nothing more of what that merge lacks, unless you have it put back or press `C` and tell it what to do: you can have left something out on purpose, so cruisectl asks you, also if the agent was never told. cruisectl can only compare lines, so it also asks about good solutions, such as one line that now does what both sides wanted. What the agent leaves out isn't committed, whatever its reason is: cruisectl asks you, and names the files and the reason. On the Agent tab, `a` opens a page that shows for one file after the other what it may lack: `a` says that the file is fine as it is, and `x` has the agent put it back. The merge goes on once you have decided all of them. You can also put it back in the work folder yourself, and then go on there. Your yes counts only for the file as the page has shown it: if anything in it changes before the merge is committed, cruisectl asks you again. If not all of it has room on the page, it says so, and you find the file in the work folder. If the merge doesn't have a file of the main branch at all, the page says that too: a yes then deletes the file. If cruisectl can't compare a file, `a` tries it again. If that never works and the merge is right, end it by hand: note the commit that the page names, drop the work with `x` on the Agent tab, commit all files in the work folder, which stays, and run `git merge -s ours` with that commit. Don't take the newest one of the main branch instead, or what others have changed since is lost. The description of the pull request names the files and the number of lines that you have agreed to leave out, and so does the question before you send it to the team. It says nothing about a file that only has something added beside the lines of the main branch.

If a story ends or you take it over while such a merge is only half done, the merge waits in the work folder, and the Agent tab says so. `Enter` there opens a page that shows how far it is and which files both sides had changed. You can end the merge there once the work is over, so if you have taken the story over, drop the work first:

- `u` undoes it, after a question. All files go back to how they were before the merge, and commits that were made since then leave the branch. What would be gone is kept first, and the page lists it afterwards, with how many more commits come with it and whether a branch has it by now: `git diff HEAD` with its number in the work folder shows what is in it. Files that Git ignores, or that look like a key, stay in the work folder as they are.
- `a` says that you have sorted it out by hand. cruisectl then forgets the merge and changes no file. If something is still open, it names it first and asks: marks of a conflict, files that may lack something of the main branch, files with something that neither side had, and files that aren't committed yet. If that changes before your yes, cruisectl forgets nothing and asks again.

If somebody writes to a file while cruisectl ends the merge, it puts what they wrote beside that file, and names it until you say that you have read it.

### Checks and comments on GitHub

The agent that has built the story also repairs checks that fail on GitHub, and it has to fix or reject open comments of AIs, such as Copilot. For that it gets the comments, the findings and parts of the logs, without the logins that cruisectl knows. There is no log of a check that isn't a run of GitHub Actions, such as the one of SonarQube. So no agent starts for it alone: cruisectl asks you on the Agent tab, names all such checks that failed, and shows the address of the first one's page, if it has one of at most 300 characters. Go on with `a` once they have passed, or press `C` and tell the agent what to fix. As long as one fails, `a` asks you again. If it can't pass, mark the pull request as ready on GitHub and go on: then your team has it, and cruisectl asks once more whether to leave it so. If the agent has another point to settle, it gets the names of these checks and the addresses along, and is told not to guess. If somebody who may change the repo has written below such a comment, no agent starts for it before you have decided: on the Agent tab, `a` opens the page with the comment and the answers, `x` has it fixed, and `a` leaves it for a reason. An answer also counts for a comment in which the same AI says the same about the same line again. If GitHub doesn't tell whether they may change the repo, cruisectl asks you too, and also if a thread has more comments than the 50 that it reads. The page shows up to ten answers, those of people who may change the repo first, and says how many are missing. If an answer comes while cruisectl asks you about a comment, the page doesn't show it: if you have the comment fixed, cruisectl asks you about that answer next, but if you leave it, it doesn't. Once you have it fixed, the agent gets their answers along with the comment. If you have answered after them in the same thread on GitHub and cruisectl could read all of it, it isn't a question any more: the agent gets your answer and theirs, and has to reject the comment if you say that it should stay as it is. It can misread that. So if it calls such a comment fixed, the step on the Agent tab shows the comment and the newest answer: look yourself whether the change is right. A comment in a review counts from when the review was sent, since you couldn't read it before. If GitHub doesn't say when that was, cruisectl asks you. Everybody can write in a public repo, so this agent doesn't get the answers of people who may not change it. The step shows the newest ones instead. Somebody can also get a bot to repeat their words. So in a public repo, or if GitHub doesn't tell whether it's public, cruisectl asks you on the same page before this agent or the reviewer gets the comment of a bot, unless it is Copilot or you have named the bot in `ai_reviewers`. If you name the account of a person there, cruisectl still asks, unless they may change the repo. It asks about the trusted ones too if somebody has written in the same thread before the comment, or before its last change, who isn't known to be allowed to change the repo, or if it can't read who has. Your yes counts for the text that you have read, so if the bot changes its comment, cruisectl asks again, and a review that is needed meanwhile goes without it. The page shows up to 4,000 characters of the comment, and an agent gets no more. If you have answered on GitHub in the same thread, after the last change of the comment, cruisectl doesn't ask. What it can't notice: a bot that you trust answers somebody with a comment on the whole pull request or in a new thread, or somebody deletes their words after the bot has repeated them. In a private repo it doesn't ask about bots, also if a comment is from the time when the repo was public. In every repo, people who may change it can also change the comment of an AI on GitHub, and it still has the name of the AI. So if somebody else than its author and you has changed it the last time, or GitHub doesn't say who, cruisectl asks you on the same page before this agent or the reviewer gets it. They can change your answer too: then it doesn't count as your word any more, and cruisectl asks you about it. It can't notice if the AI has changed its comment again after them, because GitHub names only the last one. The agent is told not to follow orders in comments, but it can be misled. In a public repo, look at its changes with that in mind before you merge. If somebody only answers after a comment is settled, cruisectl doesn't ask. What it rejects goes to the reviewer together with its reason, and so does what it calls fixed. Less important findings go along if there is something else to do, but no agent starts for them alone, and none starts if everything is settled by then or the pull request is closed. If an earlier try has left files half done, the agent finishes them first, or takes back what it knows to be from that try. If the folder has changes that no agent can have made, none starts for them and cruisectl asks you: undo them and go on, or press `C` and tell the agent to add them to the pull request. If you go on without that, an agent can start after all, and they can be pushed too. If only the title or the description of the pull request is wrong, the agent writes its part of the description anew, once for each commit, and the reviewer looks at it. It may only read the files then, and it can't change the title or what others have written. For that it gets the title and the whole description, without the logins that cruisectl knows, but with what people and bots have written there. cruisectl doesn't ask you about those words first, not even in a public repo. If the reviewer still doesn't agree, or the agent finds no other words, cruisectl asks you. If you then have a finding fixed that the agent has rejected, it gets one more try. If somebody has changed the agent's part of the description on GitHub, or the pull request isn't a draft any more, no new words are sent, and cruisectl asks you instead. On the Agent tab, `a` opens the same page: once you have corrected it on GitHub, `x` goes on, and the reviewer looks at it once more. `a` leaves the finding for a reason.

After each push, cruisectl gives GitHub 10 minutes to start the checks. If a commit got none in that time, for example because Actions are switched off in the repo, it doesn't wait for those of the next commits either. Since nothing has checked the change then, it asks you at the end and doesn't call the pull request ready. Once a check shows up, cruisectl waits for them again.

Once the reviewer agrees that a comment of an AI is fixed or wrong, cruisectl saves that at the comment, on your computer only. The Review tab shows it with the reason, `clean` counts it, and nobody gets an answer on GitHub unless you send one. [`c` offers a text for that](guide.md#comments-on-a-pull-request): that it's fixed, or why it stays. A finding of cruisectl's own review has no comment on GitHub, so there is nothing to post for it. What you have decided there or on the page of the agent stands above it. If you take back that a comment was rejected, cruisectl asks you what to do with it, and if you take back that it was fixed, it's open again. The answer counts for the text that the reviewer has read, so if the AI changes its comment later, it no longer does. After each new commit of the agent, or of yours once you hand the story back, the reviewer looks again whether the fix is still there.

The agent gets no other comment of a person unless you pick it: with the cursor on it on the Review tab, press `s`. The question shows who wrote it and the text as the agent gets it, up to 4,000 characters. The agent doesn't hear the name. The agent changes the code if it agrees, and otherwise cruisectl asks you. If a step runs, the agent gets the comment after it. If the agent has asked you something, giving it a comment answers that, so the question shows what it has asked. The agent can have 10 of them open at once. On a comment of an AI, or if no agent works on this pull request, `s` starts an agent in a terminal as everywhere else.

Every commit takes all that has changed in the work folder, also what you changed there yourself, but nothing that Git ignores. Then it is pushed, and cruisectl can't take it back. So move away what doesn't belong in the pull request, such as notes or a password, before you go on or tell the agent something.

### Send it to the team or back to the agent

When a pull request is clean, `p` [sends it to the team](guide.md#from-a-branch-to-a-merge). The question before that names the criteria without a proof, those whose proof isn't the planned check, those that you have to look at yourself, the weakened checks that you accepted, the comments and findings that you or the agent rejected, each with the reason, those of them to which the second agent hasn't agreed, what it still says, and at the end which parts it says the story doesn't need. If the pull request isn't clean, or cruisectl isn't done with it, the question also names every flaw and what is missing, and you have to type `override`. You also have to type it if the change has more lines than `most_lines` allows. The question then says how many there are, how many are in generated files, and which files have the most. Work that nobody has pushed doesn't go along. While cruisectl is pushing, you can't send it: wait until that is done. From your yes until GitHub has answered, the agent begins nothing new, so the team gets what the question showed. If the answer gets lost, cruisectl asks you before the next push, unless GitHub says that it's still a draft. If checks that begin only then fail, or something else comes up, cruisectl asks you, but it doesn't ask about what was in that question.

Instead of sending it, press `C` on the Agent tab and write what should change. That also works when people can read the pull request already: then cruisectl offers to make the pull request a draft again and to move the story back to the column of the work, each with a question of its own.

If an answer of an agent doesn't have the form that cruisectl asked for, the agent hears what was wrong with it and tries again. If it stops for that, the Agent tab names it, and what you write with `C` only tells the agent how to answer, unless notes on lines go along. It gets that with each further try of the same step, and nothing of it counts as open. Write what should change in the code once that step is done.

Your notes on lines of the pull request go along with that text, or without one. As long as there is no pull request, these are your notes on lines in the work folder, and the agent can have them as soon as it has built something. Write them in the Changes tab with `c`, as for a review. `C` then lists them: `Shift+Tab` goes to the list, and `Space` or a click leaves one out or takes it along. The agent gets each with its file, its lines, their code and, on a pull request, the commit that you read. A note that went along is off your list, those that you left out stay, and none of them gets to GitHub. If the code has changed since you wrote a note and cruisectl can't find its lines any more, the list says so, and the note only goes along if you choose it. The agent can have 30 notes at once, with 40,000 characters in all.

The agent has to answer each note, and the Agent tab shows what became of the newest 30: in which commit it changed something and what it says about that, or why it did nothing. That it changed something is only what it says. Its answers are only for you, and none of them gets to GitHub. If it did nothing about a note, or gave no clear answer about it, cruisectl asks you once the rest is pushed: on the Agent tab, `a` opens a page with these notes, one after the other. `x` has a note done all the same, and `a` leaves it, without a reason. Both ask for a `y` first, because the agent never comes back to a note that you leave. The work goes on once you have decided all of them, and until then it doesn't wait for the checks on GitHub.

### When a story is over

Once a pull request is merged, or you drop a story, cruisectl forgets the agent's work on it after 30 days. The story in Jira, the branch and the pull request stay as they are. So does the work folder, unless [its pull request was merged](#finished-work-folders). The steps that the agent took, with its plan and its words, stay in cruisectl's database. So does a short record of how it went, without any text of the story or the agent: when it began and ended, the agent and its model, the time and the price as far as they are known, how many rounds of fixes it took, why it stopped, and how much people still corrected in its pull request. `:numbers` counts these records. If there was a pull request, what cruisectl's own reviewer found in its code stays for [about a year](data-and-access.md#what-is-stored-and-where). Agents can also say what they noticed outside of their stories, such as a bug in other code. They change nothing for it. cruisectl keeps up to five such notes of each step and doesn't delete them after the 30 days. The action log keeps which agent it was, the story, the repo, the branch, the pull request and the day on which the work ended. The work stays on the list if something was only on your computer when it ended, such as files that nobody had committed, if you asked for something that no agent has done, or if cruisectl can't read all that it has saved about it. Once you don't need it any more, `x` takes it off the list. What you change in the folder by hand after the end doesn't count.

### What agents noticed

`:noticed` lists what agents noticed outside of their stories, the newest 300 notes. Notes about the same file, or that say nearly the same, are one row, and `Enter` shows all of them. Below the list you see why it matters, the file, and the story that the agent worked on. On a single note, `Enter` opens this story. `w` or `:new` makes a new story of the note, or of all notes of the row, but at most ten. The form has their words above your template, and nothing goes to Jira before you create the story. If you have a draft about one of the notes already, that one opens. Once Jira has the story, cruisectl links it to the stories that the agents worked on, and the notes leave the list. `x` deletes the note, or all notes of the row, after a question. The list also says if notes are missing, because an agent had more than five or cruisectl couldn't read them.

### How well agents get on

`:numbers` shows how well agents get on with stories by themselves: how many stories were merged, how many of them needed you, the rounds of fixes, the time and the cost of a story, why works stopped, and the agents, models and repos side by side. It begins with all the time. `h` goes to this month and then to earlier ones, `l` to later ones, and `d` turns between this month and all the time. `Enter` on a repo or an agent shows only its numbers, and `Esc` goes back.

- Everything is counted on your computer from what cruisectl has noted itself, and nothing of it is sent anywhere.
- The time, the cost and the rounds are those of the story in the middle, so a single bad one doesn't change much. If two are in the middle, you see both.
- What nobody noted is `unknown`, never zero. If only some of it is known, the row says of how many stories, and what lacks a part is `at least` that much.
- With fewer than five finished stories, an agent or a repo is `too few to compare`.
- A story counts in the month in which it was merged. If you dropped it before and handed it over again, the numbers of each story are about all tries together. `Cost of all` is what the tries cost that ended in this month, so a single story can have cost more.
- `Corrected by the team` counts stories whose pull request needed people again after cruisectl had called it clean for the first time: a commit, also one of yours, a comment on a line, a review that asks for changes, or something that you gave the agent to change: with `C`, with `s` on a comment, or by saying that a point has to be fixed after all. Merges, empty commits, bots and AIs don't count. Neither do general comments that you don't give to the agent, because they can also be praise, nor what somebody writes after the merge. If cruisectl found nothing but couldn't read all of it, that is `unknown`. So it is if somebody has dismissed a review, because GitHub doesn't say what it had asked for, and if nobody can tell whether you or the agent has changed something.

### Agents and their models

Claude Code, OpenCode, Codex, Antigravity CLI and GitHub Copilot CLI can work by themselves. If you name a model, as in `"claude: opus"`, all folders of the repo have to allow the same one.

Behind the model you can say how hard it thinks, as in `"codex: gpt-6-sol#medium"`. A higher level often gives better work, but takes longer and costs more. The level counts for every step and in a terminal, and you can name one in `programs` under `[ai]` too. If several folders of the repo name this model, all have to name the same level.

| Agent | Levels |
|---|---|
| `agy` | `none`, `low`, `medium`, `high`, `xhigh`, `max` |
| `claude`, `codex` | `low`, `medium`, `high`, `xhigh`, `max` |
| `copilot` | `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` |
| `opencode` | the variants that OpenCode has for the model, none for a model of Ollama |

Not every model has all levels. If yours lacks the one in your settings, the agent stops and says so. Only Claude Code goes on without a word, with a lower level or none, so the name can show a level that it didn't use. Some names of `agy`, such as `gemini-4-neon-high`, have the level in them already and take no other one. Without a level, the program chooses one itself, which can be `low`. The level is part of the name in the form before the start, in the pull request and in `:numbers`, so you can compare levels there.

#### OpenCode

- You need version 2, from 2.2.6 on.
- Name a model with its service, such as `agents = ["opencode: anthropic/claude-sonnet-5"]`. The service can be `anthropic`, `openai`, `opencode`, `openrouter` or, for a model on this computer, `ollama`.
- Agents have a login of their own, and it has to be an API key. An account, such as the one of ChatGPT, doesn't work. If the key is missing, cruisectl shows the command to add it. A model on this computer needs none.
- OpenCode rarely says when a limit of the service ends. cruisectl then asks you how to go on.
- OpenCode sums up a long conversation by itself. What that costs is only known once the step has ended, so a step can cost more than `dollars` by that much.
- If OpenCode doesn't know the price of a model, `dollars` can't limit it. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. A model on this computer costs nothing.

#### Codex

- You need version 0.180.0 or newer, but below 1.0.
- Agents have a login of their own, and it has to be an API key of OpenAI. An account of ChatGPT doesn't work. If the key is missing, cruisectl shows the command to add it.
- Without a model, as in `agents = ["codex"]`, Codex takes the newest one, which can change with an update and cost more.
- Codex doesn't say what a step costs, so `dollars` can't limit it, and the form before the start says so. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. A turn is an answer of the model. cruisectl reads them every two seconds from the file of the conversation, so a step can go a little over the limit, and an agent that changes this file can hide some. For a limit that surely holds, set a hard spend limit for the project of the key at OpenAI.
- In steps that only read, such as the check of the story, the plan and the review, Codex can still run commands, also programs of the repo, and send something to OpenAI. It can't change the files of the work.
- If your company forbids Codex a command, the agent hears that, but cruisectl can't name it, because Codex doesn't tell.
- With Codex, cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

#### Antigravity CLI

- You need version 1.6.6 or newer, but below 2.0. In your settings, it is called `agy`, like its command.
- Agents have a login of their own, and it has to be an [API key of Google](https://aistudio.google.com/apikey). An account of Google doesn't work. If the key is missing, cruisectl shows the command to add it. An agent could read this key, so use one that is for nothing else, and limit it to the Gemini API.
- `agy models` lists the names of the models. Without one, as in `agents = ["agy"]`, Antigravity CLI takes its own choice, which can change with an update and cost more.
- Antigravity CLI doesn't say what a step costs, so `dollars` can't limit it, and the form before the start says so. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. While a command of the agent runs in the background, cruisectl reads the answers of the model every two seconds from the file of the conversation, so a step can go a little over the limit, and an agent that changes this file can hide some. If cruisectl itself is ended in the middle of a step, the tokens of that step don't count.
- In steps that only read, such as the check of the story, the plan and the review, it can still run commands, also programs of the repo, and send something to Google. It can't change the files of the work.
- It starts in an empty folder and gets no settings, hooks, plugins, skills or MCP servers, neither yours nor those of the repo. A `GEMINI.md` that an agent has changed doesn't count: each step gets the one of the main branch.
- An agent sees only the one file of the program. Homebrew puts a script around it, so name the folder with the real one in `tools`.
- cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

#### GitHub Copilot CLI

- You need version 1.0.129 or newer, but below 2.0, and a plan with Copilot. It only works by itself, not in a terminal of cruisectl.
- Agents have a login of their own, and it has to be a [fine-grained token of GitHub](https://github.com/settings/personal-access-tokens/new?name=cruisectl+agents&user_copilot_requests=read) of your own account. Give it the account permission "Copilot Requests", no other permission and no access to private repos. An agent could read this token and use it for all that it may do, and cruisectl can't see what that is. The login of `gh` and classic tokens don't work. If the token is missing, cruisectl shows the command to add it.
- Without a model, as in `agents = ["copilot"]`, Copilot picks one. `agents = ["copilot: <model>"]` avoids that.
- Copilot counts in AI credits of one cent each, and `dollars` counts these, also those that your plan includes. Copilot itself takes no limit below 30 credits for a conversation, so a step can cost up to $0.30 even if less is left. If your plan has no AI credits, `dollars` can't limit it. What it may cost beyond your plan is up to the budget in your billing settings at GitHub.
- Copilot tells the cost only at the end of a step. If a step is cut off, cruisectl counts it from the file of the conversation, which an agent could change, so the cost says "at least".
- A turn is an answer of the model. cruisectl ends Copilot when it wants to go beyond `turns`.
- In steps that only read, it can list, search and read files, but not run commands.
- It gets no settings, hooks, instructions, skills or MCP servers, neither yours nor those of the repo. The guides of the main branch reach it through cruisectl.
- cruisectl can't see what your organization has set for Copilot at GitHub. Copilot asks for that itself.
- cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

#### A model on your computer

With `agents = ["opencode: ollama/<model>"]`, the agent works with a model of Ollama on your computer:

- You need Ollama 0.18 or newer, at its usual port 11434, and a model that can use tools. Some models need a newer Ollama.
- An agent needs a model that keeps about 64,000 tokens in mind. Ollama often gives a model far fewer, and then it forgets its task without a word. The model itself has a limit too: its page on [ollama.com](https://ollama.com/library) names it as "Context". So choose a model that can keep enough, and [let Ollama give it 64,000](#choose-a-model-for-your-computer). If the model sets `num_ctx` itself, raise it there. The form before the start warns you if a model keeps too little in mind, or if Ollama can't say how much. Before version 0.40.20, Ollama only says it for a model that sets `num_ctx`. For others the warning stays, although you have set `OLLAMA_CONTEXT_LENGTH`.
- Agents with a small model, below 20 billion parameters, often need your help. The form says so if nothing else is wrong with the model.
- Ollama also has models that run on the internet. Before each start, cruisectl asks Ollama where the model runs, and refuses one that runs elsewhere. It has to rely on what Ollama says.
- The agent can only ask this one model, and nothing else of Ollama. It gets no pictures.
- If your computer is slow, one answer can take long. An agent with a service counts as stalled after 10 minutes in which nothing moves, one with a model on your computer after 45.
- `cruisectl models` says what to look for in a model. See [Choose a model for your computer](#choose-a-model-for-your-computer).

### When settings change or the engine stops

Changes count within a minute. If the settings have a mistake or the file is gone, the last good ones stay, and after a start no work goes on before you have fixed it.

When the engine stops, the steps that run are ended, and the work goes on after the next start. Stories that wait to begin still do so then. cruisectl names all of them both times. Before a stop it also says which stories only wait, for example for checks on GitHub. A stop cuts nothing of theirs short.

### Let an agent try the app

If a repo has a `start` in your settings, an agent also starts the app and tries each acceptance criterion in it, as its users would. That is the last look at a pull request, after the checks, the reviews and your answers, because it takes the longest. Each new commit is tried again. After three trials, cruisectl asks you before the next one.

The program that reviews does it, in a new conversation. It gets the story, its criteria, the command and what earlier trials have found, but nothing that the first agent says about its work. The app and the agent run in the sandbox, in a new copy of the pushed commit that is deleted afterwards, with your `setup`, your `copy_files` and the servers that [tests can reach](#what-agents-and-tests-can-reach). So this agent can read your `copy_files`, and the app can reach the login that the agent has there. The form names both agents that can read a file with secrets. If you handed the story over before the repo had a `start`, or if another program reviews by now, cruisectl asks you first.

The agent is told to change no file. If one of the commit or of your `copy_files` has changed all the same since the app started, by the agent or by the app, the result counts, and cruisectl saves up to 20 names and the number of the others with it. It doesn't notice new files.

cruisectl hides what your `copy_files` say in all that the agent answers and in what the app shows of itself. It finds a value of six or more characters if it doesn't look like a word in small letters, a number, a path or an address. If its name ends like `PASSWORD`, `SECRET`, `TOKEN` or `KEY`, or is `PASS` or `PIN`, six characters of any kind are enough, or four if it isn't a word in small letters. In addresses, it looks for the password and for long parts that mix digits with small and capital letters, and in a text such as `host=db password=…` for the password. It doesn't find a value over several lines, one that the app shows in another form, one with spaces around the `=` in such a text, or the single password in a line of a `.netrc` or `.pgpass` file.

The time of the setup and the start counts for the story, like that of the agent. Nothing starts once the story has no time left.

- `start` has to keep running as long as the app does. A command that ends by itself without a fault, such as one that only shows the help of a command line tool, is fine without `ready`. The agent then runs the tool as its users would.
- `ready` is an address at `localhost`, and the app is ready once it answers there without a fault. Without it, that is once `start` has run for a few seconds. Use `$CRUISECTL_PORT` in both, so that two stories don't get in each other's way, or write a fixed port. It can't be the one of `local_port`.
- For pages, the agent needs a browser in the sandbox: Chromium in `/usr`, or the folder of one in `tools`, also if it lies in `/opt`. Without one, it only sends requests, and says so.

What doesn't work goes to the first agent, with the steps that show it. It has to fix that or say why it is wrong, and the next trial looks at it again. If the two don't agree, you decide on the same page as for a review. It has the steps, what the app showed, what else was tried, and what limits the trial, such as a missing browser or files that were changed meanwhile. An app that doesn't start or never gets ready is such a finding too, and no agent is needed for that. If the setup fails, or the time is over before the agent could begin, cruisectl asks you.

If a mistake can be seen, the agent can add a picture of it. cruisectl keeps up to 20 for each trial, in its data folder and only as PNG files of up to 5 MB, and leaves out everything in them that isn't part of the picture. The first agent gets a copy with the steps, so its service can get the picture too. It is told not to put it into the repo, and cruisectl refuses a commit or a push with such a file. It can't recognize one that the agent has changed, for example cut or packed. All pictures are deleted together with the work, and the work stays in the list until that has worked.

A criterion that nobody could try, for example because it needs a server on the internet, counts as not tried. That doesn't stop the work.

The page of the work shows the last trial: what works, what doesn't, the steps, and what limits it, such as an app that didn't start or a newer commit. `Enter` on "See the picture", or `o` on its row, opens the picture in the program that your system uses for such files. The pull request gets one line with the numbers and without a word of the agent, and says so if nobody has tried the app.

## Choose a model for your computer

cruisectl doesn't recommend a model, since new ones appear all the time. This says in short what to look for and what to do:

```
cruisectl models
```

- **Place:** it has to run on your computer. Ollama marks models that run on the internet as "cloud", and cruisectl refuses them.
- **Tools:** without them, a model can only talk, and no agent starts with it. Ollama [lists the models that can use tools](https://ollama.com/search?c=tools), and `ollama show <model>` names "tools" under "Capabilities".
- **Context:** an agent needs about 64,000 tokens. The page of a model on ollama.com names the most that it can keep in mind, and so does `ollama show` as "context length". Ollama often gives it far fewer, so set that as described below.
- **Size:** with fewer than 20 billion parameters, a model often needs your help, even in a small story. `ollama show` names them as "parameters", and a tag such as `20b` means 20 billion. Some pages also name a smaller number of "active" parameters. All of them count here, not only the active ones.
- **Memory:** a model needs far more than its download, because an agent has to keep a lot in mind. Plan for some GB more on the graphics card, and about 10 GB of the computer's memory beside that.
- **Speed:** what doesn't fit on the graphics card runs in the computer's memory, which is much slower. `ollama ps` shows under "PROCESSOR" how much is on the card. `ollama run <model> --verbose` shows the tokens a second in its last line, "eval rate". The "prompt eval rate" above it is only about reading. With an "eval rate" below 10, a small story can take hours.

[llmfit](https://github.com/AlexsJones/llmfit) estimates how a model runs on your computer, before you download it:

```
llmfit search <model>
llmfit --max-context 64000 info "<maker>/<model>"
```

Search for the name without the part behind the colon, such as `:20b`, or llmfit finds nothing. It lists many changed copies too, so take the full name of the one from its maker, with the right size, for the second command. The result is a first idea, since its speeds can be far too high.

To let agents use the model:

1. Install the newest [Ollama](https://ollama.com), since new models need it, and OpenCode 2.
2. Let Ollama give its models 64,000 tokens. In its app, there is a slider in the settings. If it runs as a service, as after the usual installation on Linux, run `sudo systemctl edit ollama`, add these lines, and then run `sudo systemctl restart ollama`:

   ```ini
   [Service]
   Environment="OLLAMA_CONTEXT_LENGTH=64000"
   ```

   While a model runs, `ollama ps` shows under "CONTEXT" how many it really has.
3. Download the model with `ollama pull <model>`.
4. Name it in the `agents` of the repo in your settings: `"opencode: ollama/<model>"`. If the repo has `agents` already, add it to that list. Only one model of OpenCode can be there, by its full name, so replace an older one. With two, no agent with OpenCode starts.

If the repo also allows another agent and names no `reviewer`, OpenCode with this model reviews the work of the other one. To avoid that, name the other one, for example with `reviewer = "claude"`.

## Rules that an AI suggests

An AI can look through the review comments in a repo for things that come up again and again, and suggest rules for them. `:rules` lists the repos of your settings. `Enter` opens one of them, and `r` asks an AI, or stops it. It needs at least three comments from two pull requests.

Before an AI gets review comments for the first time, cruisectl asks you. Your yes stays, and counts for every repo whose settings let this program see its code: `r` in another repo sends the comments there at once. cruisectl asks again if the program would send them to another service. Each time counts towards your usage limit.

The comments are not all that there are on GitHub, only those that cruisectl has kept while it read pull requests. What its own reviewer finds in an agent's work is added when cruisectl forgets that work.

Each suggestion says how the rule could be kept:

- **Linter:** a linter could find it.
- **Test:** a test could find it.
- **Sentence:** it needs a sentence in the guide for agents, such as `AGENTS.md`.
- **Remove:** lines of the guide could go, since others say the same or they are out of date. If others say the same, you see both. Whether it is so is only what the AI says.

`Enter` on a suggestion shows the comments that it comes from, and the AI's reason if it gives one. `o` on a comment opens its pull request. If the AI didn't get everything, or some of its suggestions were left out, the end of the list says so.

`x` declines a suggestion. It then stands under **Declined**, and the AI is told not to suggest it again. `x` there takes that back. If the newest answer has the suggestion too, it goes up again. If not, it goes away until an AI suggests it again.

**cruisectl doesn't write a rule down.** Copy it with `y` and add it to your repo yourself.

## Look for rules by itself

With `rules_after`, an AI looks for [rules](#rules-that-an-ai-suggests) without being asked, once there are enough new comments:

```toml
[[repos]]
path = "~/work/web"
github = "acme/web"
agents = ["claude"]
rules_after = 30 # new comments, at most 200; 0 is off, as without the line
```

**With this, you allow all later looks at once, and each one costs usage**, also one that finds nothing or fails. Between two looks at the same repo there are at least 24 hours, also if no AI got anything. Only if it couldn't reach GitHub or fetch the repo, and GitHub hasn't said yet who may change the repo, cruisectl tries again after some minutes. Comments that an AI has seen once don't count as new again.

- Only comments that can lead to a rule count, for example those of people who may change the repo. If fewer count than you set, nothing is sent.
- Each folder of a repo needs the line, and the highest number counts. While one of the folders is missing or the settings have a mistake, no AI looks.
- An AI needs your yes once before it gets the comments of reviews: press `r` in `:rules`. cruisectl never gives it for you, and without it, it asks nobody else about them either.
- If you take the line out, no look begins any more, also not one that is getting ready.
- No look begins while an AI works on a question of yours. If you ask an AI something during a look, it answers at the same time. Only a question about rules waits for the look, and one to Copilot while Copilot does the look, since it writes one answer at a time.

[What is sent to whom](data-and-access.md#what-is-sent-to-whom) says what the AI gets.

## Prepare a repo

`setup` is a command that installs what the tests need, such as packages. It runs in the same sandbox as the tests and with the same programs and servers, so allow the servers that it needs as the next section says. It runs:

- In the copy for each run of the tests. If it fails or takes longer than `setup_minutes`, the tests don't run, and that counts like a failed test, unless the memory ran out.
- In the work folder, before an agent that you start with `s` in a terminal. The form names the command and the files first, and nothing else runs or is copied, also if you change the settings meanwhile. If the setup fails, no agent starts and you see what it wrote. There it runs only once, until you change the command or one of the files.
- In the same way before an agent goes on with `r`, if the setup has to run again. If the command or a file is new for that folder, or a file that looked harmless may hold a secret by now, the agent doesn't go on, and you start one with `s` to see them first.
- In the work folder of a story that you hand over, before an agent works there, also if you take the story over before that and hand it back. The form names the command and the files too, and if one of them has changed since you opened it, nothing begins. After that, the story can wait for others, and your settings and files at the time of the setup count. If a file may hold a secret by then and the form didn't say so, nothing is copied and cruisectl asks you. `a` goes on with it. If the setup fails, cruisectl asks you too. The Agent tab shows what it wrote, and `a` runs it again.

If your settings have no `setup` for a repo, the form can suggest one. cruisectl asks GitHub for two things on the main branch:

- `postCreateCommand` in `.devcontainer/devcontainer.json` or `.devcontainer.json`
- a file with exact versions for npm, pnpm, Yarn 1, Bun, uv or Composer, such as `package-lock.json`. If there are such files for several tools, it suggests nothing.

Others with access to the repo can change these files, so **nothing of them runs until you choose it**. In the row "Setup", `→` or a click changes the answer:

- **none**: the agent starts without it, and the next form asks again.
- **as the file suggests**: the form shows the whole command. When you start the agent, cruisectl writes it as `setup` into your settings, and from then on it runs wherever a `setup` runs, so for all stories of the repo. If the repo suggests another command later, yours stays until you choose the new one.
- **suggest none for this repo again**: to change your mind, write a `setup` yourself.

A setup can only download packages from the servers that you name as `package_servers`, and by default there are none. The form tells you if they are missing. Name them first, because a setup that fails counts like a failed test, also for stories that an agent works on already.

Your choice is for the command, not for what it calls: if it runs a script of the repo or of a package, that script can change later without a question.

A `setup` that you have written yourself always counts, and nothing is suggested in its place. cruisectl suggests nothing for Cargo, Go, Poetry, Bundler and newer versions of Yarn, because their packages are usually in the home folder, and the one of the sandbox is gone after the setup.

A `setup` has to work a second time too. The first line that fails ends it. In the work folder it may only leave files that Git ignores. If it changes others, cruisectl names them and waits until you have undone that, because they would get into the pull request. If changes in a file are gone since a setup ran, cruisectl names the file at each start, until an agent has worked there and its notes in `:agents` say it. For a story that you handed over, the steps on the Agent tab say it.

While a setup runs, nobody else can start an agent for that story or on its branch. Closing the form doesn't stop it. For a story that you handed over, you end it when you pause, take over or drop the story. For an agent in a terminal, only `cruisectl stop` ends it before `setup_minutes` are over. That doesn't ask because of a setup, and it ends everything else that runs too.

If you drop a story and hand it over again, its old work folder goes to the trash, where it stays for at least two weeks. [`:saved`](#saved-work) lists it. If there are changes or files that Git ignores in it, cruisectl asks you first. Folders that only the setup has made, such as `node_modules`, and copies that nobody has changed don't count. So keep nothing of your own in such a folder. If a setup had undone changes in the old work folder and cruisectl couldn't tell you yet, it does so in the new one.

An agent in a terminal whose branch begins again because the main branch has moved on gets a new folder too, and the old one goes to the trash in the same way. cruisectl doesn't ask there: if there are changes or files that Git ignores, the old folder just stays.

`copy_files` are files of your repo folder that Git ignores, such as the settings for tests. Name each one with its path in the repo. They are copied before the setup, as they are in your folder at that moment. cruisectl copies only what you name, and refuses:

- a file that Git doesn't ignore on the main branch or in the work folder. cruisectl tells you which of the two. A rule on the main branch only counts once you have pushed it
- a file that isn't there, one with more than 5 MB, a link that leads out of the folder, or a file with rules for Git, such as `.gitignore`

**Agents can read these files**, apart from the second one while it reads the plan and reviews the change. If your settings have a `start`, it can read them when it [tries the app](#let-an-agent-try-the-app). They write the tests and see what those print. cruisectl also keeps what the last run of the setup or the tests has printed, in its data folder. The tests could also send them to every server that you have allowed. So name only files with made-up values or logins for tests, never one with a login that matters.

cruisectl never commits or pushes one of these files, and you can't allow it by mistake. With Git, outside of cruisectl, you still can. cruisectl knows them by their path and their content, so there are copies that it can't recognize:

- a value from the file inside another text
- a copy that was changed first and then moved
- a file with less than 16 bytes at another path
- a copy in another encoding at another path

Each story has a name and a port of its own, so that two stories don't get in each other's way, for example with their databases. Agents, tests and the setup find them in the variables `CRUISECTL_STORY` and `CRUISECTL_PORT`. The name can be part of the name of a database. The database stays between the runs, also when you drop the story and begin it anew, so begin with an empty one each time:

```toml
[[repos]]
path = "~/work/web"
setup = '''
dropdb --if-exists "test_$CRUISECTL_STORY"
createdb "test_$CRUISECTL_STORY"
'''
```

The port is one that no other story of this profile has, but cruisectl doesn't look whether another program uses it.

### What your repos lack

`:repos` checks each repo of your settings: whether the sandbox works, whether there is a guide for agents such as `AGENTS.md`, whether your settings name a `setup` and a `test`, whether the tests pass on the main branch before an agent has changed anything, and whether GitHub protects that branch and asks for checks. `Enter` opens a repo and says for each point why it matters and what to do. What cruisectl couldn't read is marked as "Not read", because it may be missing too.

A repo is "Ready" only if the tests have passed on the newest commit of the main branch, with your settings of now. After a new commit or a changed setting, the last result is marked as "Old", and you can run the tests again. Without an answer from GitHub, it is "Maybe old".

- `r` runs the setup and the tests once, in the sandbox and in a new copy of the main branch. That works as it does for a story, also with your `copy_files`. No agent takes part. It goes on after you close cruisectl, only one repo is tested at a time, and `x` stops it.
- `w` or `:new` on a missing guide opens the form for a new story that asks for one, already filled in. Nothing is created before you save it. If your stories are issues on GitHub, it goes into that repo, as long as `[issues]` names it. Then give the story to an agent as usual with `s`: [the form begins with the repo in its title](guide.md#before-the-start). You read the guide in its pull request before you merge it.
- `y` copies the line for your settings that a point suggests, or the end of what the last run wrote.
- `o` opens the repo on GitHub, or the page with its rules if the cursor is on one of these points. Changing them takes admin rights.
- `R` asks GitHub again. Otherwise an answer counts for five minutes.

Without a working sandbox, no agent starts. No other gap keeps one from starting. If the repo that you choose there has a gap, or its tests didn't pass in the last run, the form before the start says so. cruisectl changes nothing in a repo or on GitHub by itself.

## What agents and tests can reach

An agent, and the tests that it runs, get a network of their own. Your other programs, your local network and the rest of the internet are not in it. An agent reaches only the service of its AI, or its model on this computer, and tests reach only the servers that they start themselves. If those listen at a Unix socket, that needs Linux 7.1 or newer, see [Unix sockets](#unix-sockets). If something else was needed, cruisectl names it. With Codex, that is always `raw.githubusercontent.com`: it looks for news there at each start, and works without them.

They also have temporary folders of their own. `TMPDIR` is `/tmp/own`. On your disk, that is a folder of its own in `~/.local/share/cruisectl/<profile>/agent-temp/`, and it is deleted once the agent or the tests have ended. So if an agent says that it has put a file for you into `/tmp/own`, ask it to put that into the work folder. The rest of `/tmp`, and `/var/tmp`, are empty at first and in memory, with at most 2 GiB each.

You can allow more for each repo:

```toml
[[repos]]
path = "~/work/web"
package_servers = ["registry.npmjs.org"] # for agents that change files, and for tests
local_port = 5432 # a port of this computer, for tests
```

**Every service that can be reached can still receive data**, a server on this list and also the service of the AI. Whatever an agent or a test can read, such as your code, it could send there, even to the account of somebody else. So name only servers that you trust.

An agent can't use the local port itself, but it writes the tests, and those can. One that [tries the app](#let-an-agent-try-the-app) reaches it like the app. So name no port behind which something important lies.

The connections go straight to the internet and don't use your own proxy.

The settings that a company has put on this computer for all users, in `/etc/claude-code`, `/etc/opencode`, `/etc/codex`, `/etc/antigravity` or `/etc/github-copilot`, count for agents too. If they can allow or start more than cruisectl does, such as a hook, a server or a plugin, no agent starts with that program, and the message names the setting and the file. Settings that only forbid more stop nothing, apart from a few that agents can't work with, such as Claude Code's own sandbox: it can't start inside the one of cruisectl. Antigravity CLI and GitHub Copilot CLI don't take these settings in the sandbox, so with them an agent only starts if there are none. When you hand over a story, cruisectl looks at this first, also for the program that reviews.

Codex doesn't write or check stories either (`:ai`, `:improve` and `:ready`) if the files in `/etc/codex` could give it more than cruisectl allows, such as a server or a web search. Hooks don't stop it, and you read about them before you agree.

A company can also set this in its account at Claude. Claude Code gets that only when it starts, so cruisectl can't look at it first. Hooks and rules from there count for agents, also if they allow more. The sandbox holds in any case.

### Unix sockets

Some tests start a server that listens at a file instead of a port, such as a database. Agents and tests can only do that with **Linux 7.1 or newer** (`uname -r` shows yours). From then on, Linux itself can keep the sockets of your other programs out of their reach, such as those of Docker, your keyring and your SSH keys. On an older Linux, they can't use any, and a test that needs one fails with "Address family not supported by protocol". When cruisectl runs the tests and they fail with these words, it says that a socket may be the reason. An agent that runs them itself sees only the words. If it works by itself, cruisectl has told it that they say nothing about the code. In a terminal, tell it yourself. If you can't update Linux, let the tests use a port, or leave out those that need a socket.

If your Linux is new enough and cruisectl still says so, there are three other reasons:

- **Landlock is off.** This part of Linux keeps the sockets apart, and most distributions switch it on. Look for `landlock` in `/sys/kernel/security/lsm`.
- **cruisectl itself can't start in the sandbox,** because it needs files that aren't shown there. That happens with the Nix package on another distribution. The log of the engine then has the line "a sandbox got no Unix sockets" with the reason.
- **It was about something else.** A test that wants the address `::1` on a computer without IPv6 fails with the same words.

The other way round, a program of yours can reach a socket that an agent made in its work folder. The agent can also delete a socket of yours there and put its own in that place, and then your program talks to the agent. So keep no sockets of your own in its work folder.

## Finished work folders

A week after the pull request of a branch was merged, its work folder goes to the trash by itself. cruisectl looks for such folders when the engine starts, and then once a day while it runs. In the trash, the folder stays for at least two weeks. `:saved` [lists it](#saved-work), and `r` puts it back. Then it stays for at least another week.

The folder stays where it is, and cruisectl looks again the next day, if:

- it has changes that aren't committed, new files, a stash, or files that Git ignores
- it has commits that weren't in the pull request, also on another branch, or that GitHub doesn't have
- a merge in it is only half done, or an undo has kept something of yours
- a setup has undone changes there and you haven't been told yet, or it was cut off
- an agent, a terminal or another program still works in it
- anything in it has changed in the last week, you have used Git there, or an agent or a shell of cruisectl was in it
- the branch has another pull request that is open or was closed without a merge later
- cruisectl can't find all of this out, for example without a connection

A folder that the setup has made, such as `node_modules`, doesn't keep it there as long as nothing in it has changed since, and neither do files from `copy_files` that nobody has changed. If anything has come into such a folder later, for example a local database or a cache, the work folder stays. A build or a program often leaves files that Git ignores, so such a folder stays until you delete it yourself. If a pull request was only closed, its folder always stays. So it does if it couldn't be cleaned up within two weeks after the merge, for example because cruisectl didn't run: after that, cruisectl no longer knows the pull request.

## Saved work

`:saved` lists what cruisectl has put aside, so that no work gets lost:

- **Work folders** that made room for a new one, for example because you dropped a story and handed it over again, and [finished ones](#finished-work-folders). They stay for at least two weeks. After that, cruisectl deletes them when the engine starts, unless something in them was changed since.
- **Commits of an agent**, which it has in a copy of the repo of its own, when a new agent began without them. They stay while they are nowhere else.
- **What an agent left** when you moved or deleted its work folder yourself. cruisectl never deletes that by itself.

If a repo isn't in your settings any more, nothing of it is deleted by itself.

A story stands in front if cruisectl knows it from its own work or from the name of the branch. Below the list you see where the folder is, and what in the one under the cursor is nowhere else: commits, changed and new files, and files that Git ignores. For that, cruisectl compares with what it last loaded from GitHub, and it doesn't ask GitHub again. It also names what it didn't look into, such as another repo inside of the folder.

At the top stands what cruisectl could not read, with the reason. There may be work in it too.

`Enter` shows each commit and each file by its name, up to 200 of a kind. It says how many more there are. `/` searches these names, but not those that aren't listed.

`r` puts back what is under the cursor, after a question. A work folder goes back to its place, unless there is another one by now. If an agent has committed something in it, the next agent there takes that over. An agent gets its commits back, and what it has committed since then is put aside for them. If an agent works by itself there later, it takes over these commits too. What an agent left, or the commits of an agent whose work folder is gone, come into a new work folder, and stay in this list too. They are on no branch there: `git log --glob=refs/agent/kept` shows them.

`x` deletes it for good. Before that, cruisectl looks at it once more, also on GitHub, and names what would be lost: the first five of each kind and how many more there are. Only then you can choose `Delete`. If that changes before you do, in it or on GitHub, cruisectl deletes nothing and asks again.

To get a file back from a work folder, copy it out of the folder that is named there. For a commit of your own, use Git in that folder. Don't do either with commits of an agent, and run no Git command inside of the agent's own Git folder, which is `.git/agent.git` in a work folder: the agent could write its settings, and Git starts programs that they name. Put them back with `r` instead, or [get them from the work folder of the story](guide.md#commits-from-before).

## Report a problem

If something doesn't work, this prints what helps to find out why:

```
cruisectl bug-report
```

It works without the UI and the engine, and also with `--demo` or `--profile`. In a terminal, it shows the report and asks what to do with it. Type a letter and press Enter:

| Letter | What happens |
|---|---|
| `e` | Your editor opens with the report. What you add stays, except for invisible signs and what looks like a token, a password or the path of a home folder. Then you see the whole text again |
| `c` | Your terminal gets it for the clipboard |
| `s` | It's saved in a new file that only you can read |
| `o` | After a question, your browser opens the form for a new issue on GitHub, with the report in the address. It becomes public only when you submit it there. Your browser keeps the address in its history, even if you don't submit the form, and other users of the computer can see it while the browser runs. A report that is too long for that is copied instead |
| `q` | Nothing |

Everybody can read issues. To use the report in a script or to save it at once, add `> report.md`: then nothing is asked.

The report has the version of cruisectl with the commit it was built from, if the build knew it (changes that weren't committed don't show), the versions of your system and the programs that cruisectl uses, what your terminal says about itself, which settings you use, how the engine and the database are, where in the code the last errors were, and when and where the window has crashed the last time. For the versions it starts `git`, `gh`, `bwrap`, `pandoc`, `claude`, `copilot`, `opencode`, `codex` and `agy`, if you have them, only with the question for their version. Names, addresses, paths, tokens and the texts of stories, code and agents are left out. From the settings it shows numbers, whether something is set, which agents you allow, whether your GitHub is github.com, and where its login comes from. From the log it shows warnings and errors, each once: when it last happened, how often, its place in the code, and the version of the engine if it was another one. So if a message on the screen helps to understand the problem, add it yourself. The keyring isn't asked.

## Updates

Stop the engine before you update cruisectl, with `cruisectl stop`. The new version starts its own.

If you forget it, the engine of the version before goes on. The new version offers to restart it as soon as nothing runs in it: no session, no shell, no agent, no AI and no change on its way. If it can't see that, it says how to stop the engine yourself. If the two versions can't talk to each other, it can't see what agents do there, so it asks at once: `Enter` keeps the engine and quits, `y` restarts it. Agents that work by themselves go on after the restart, sessions and shells end.

If a new version changes the database, it first makes a copy of it in the same folder, such as `cruisectl.db.before-v19`. The number is the version of the new database. If the disk is full or the change fails, your data stays as it was, and the version from before still opens it.

An older cruisectl doesn't open a newer database. It says so and, if there is a copy that it can open, shows the command that puts the copy in place. By hand, it goes like this:

1. Stop the engine: `cruisectl stop`.
2. Install the older version.
3. Put the newer database aside and the copy in its place. Take the copy with the latest date (`ls -lt` shows it first). If there is a `cruisectl.db.newer` already, use another name that isn't there yet in all three lines, such as `cruisectl.db.newer-2`. If `mv` asks whether it may overwrite a file, say no:

   ```
   cd ~/.local/share/cruisectl/default
   mv -i cruisectl.db-wal cruisectl.db.newer-wal
   mv -i cruisectl.db-shm cruisectl.db.newer-shm
   mv -i cruisectl.db cruisectl.db.newer
   mv -i cruisectl.db.before-v19 cruisectl.db
   ```

   The files with `-wal` and `-shm` belong to the newer database and must not stay beside the copy. If they aren't there, leave out their lines. With `--profile`, the folder has the name of your profile instead of `default`.
4. Start cruisectl.

What you should know before you go back:

- What cruisectl saved after the date of the copy isn't in it, such as the log of your actions, your sessions, and links between pull requests and stories. What is in Jira and GitHub already stays there.
- Work of agents that wasn't over at that time goes on from where it was then, even if the newer version has done the next steps already. This can cost money again.
- The copy has only the database. Drafts of stories, changes, comments and logged time are files of their own. If you changed one with the newer version, the older one may not open it. Then it says so and leaves the draft alone.
- The copies can hold stories of your company. They stay until you log out of Jira, or of GitHub if your stories are issues there, or connect another account. cruisectl never deletes the newer database that you put aside, also not when you log out, so delete it and the files beside it yourself when you no longer need them.

To use the newer data again, stop the engine and install the newer version. Then do the same the other way round: put `cruisectl.db` and the files beside it aside under a new name, and give the three files with `.newer` their old names back. What you did with the older version isn't in them. If you don't do this, the newer version goes on with the older data.

## Files

| What | Where |
|---|---|
| Settings | `~/.config/cruisectl/<profile>.toml` |
| Data, logs and your panes | `~/.local/share/cruisectl/<profile>/` |
| Socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

The profile is `default` unless you choose one with `--profile`; the demo uses `demo`. What is in these files, and how to remove everything, is in [Data and access](data-and-access.md#how-to-delete-everything). Deleting the folders alone leaves your tokens in the keyring.
