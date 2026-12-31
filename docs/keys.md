# Keys and commands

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

In the Review tab, `c` answers the comment under the cursor, `a` resolves its conversation or opens it again, and `x` rejects a comment of an AI with a reason. [Comments on a pull request](pull-requests.md#comments-on-a-pull-request) says more. On [what an AI prepared](pull-requests-with-ai.md#answers-prepared-by-an-ai), `c` opens the form with its draft, and `x` puts it away or brings it back.

On a pull request, `a` approves the code, `x` asks for changes and `p` sends it to the team. In its Changes tab, `c` writes a note on the selected lines, `d` shows only what is new since you last looked, and `e` opens the file in your own [editor](pull-requests.md#the-changes-of-a-pull-request). On a [hint](pull-requests-with-ai.md#hints-for-a-review) of an AI, `c` turns it into a note and `x` puts it away or brings it back. There is a page with [the whole way](pull-requests.md#from-a-branch-to-a-merge).

In a story, `Enter` also opens the link in the selected row, and `Esc` then goes back to the story before.

Above an open story stand the way back, its title and its state, and what else needs you. A click on the name before the title leads back. A form over it hides the tabs. In a narrow pane, only the open tab has its name.

The Overview tab begins with what needs you, the next step with its key, and what others do. "Next" instead of "Needs you" means that nobody waits for it. `Enter` on that step does it. On a criterion, `Enter` opens [its proof](follow-agents.md#what-shows-that-a-criterion-is-met): the file as the reviewed commit has it, or the log of the check. Without a proof, it goes to the reason.

| Command | What it does |
|---|---|
| `:menu` | Search everything you can do, like `Space` |
| `:work` | What needs you, and what is next |
| `:board` | The board of the sprint, or the whole board if it has no sprints |
| `:backlog` | The sprints and the backlog in order |
| `:pipelines` | Runs of GitHub Actions |
| `:agents` | Coding agents and shells |
| `:queue` | Stories that agents build by themselves |
| `:noticed` | [What agents noticed](follow-agents.md#what-agents-noticed) outside of their stories |
| `:numbers` | [How well agents get on](follow-agents.md#how-well-agents-get-on) with stories by themselves |
| `:saved` | [Work that was put aside](work-folders.md#saved-work), so that it isn't lost |
| `:why` | [What holds up](pull-requests.md#why-a-story-is-stuck) the story or the pull request, like `W` |
| `:repos` | What your repos lack before agents work in them |
| `:rules` | [Rules](pull-requests-with-ai.md#rules-that-an-ai-suggests) that an AI suggests for your repos, from what reviewers say again and again |
| `:shell` | Open a shell |
| `:run` | Start a workflow of GitHub Actions |
| `:new` | Write a new story |
| `:log-time` | Log time on the story |
| `:unsent` | Comments and time that Jira doesn't have yet, and comments to check |
| `:ai` | Let an AI write a story from the words behind it, or suggest the next ones |
| `:improve` | Let an AI rewrite the story, with the words behind it as your note, or stop that. You see the change before Jira gets it |
| `:hints` | Let an AI look at the changes of the open pull request and say where to look closely, or stop that. Only you see [its hints](pull-requests-with-ai.md#hints-for-a-review) |
| `:split` | Let an AI say how the open pull request could become several smaller ones, or stop that. Only you see [what it says](pull-requests-with-ai.md#a-pull-request-that-is-too-big) |
| `:split change` | Move, join, rename or drop these parts and their files. Only you see that |
| `:answers` | Let an AI prepare answers to the comments in your own pull request, or stop that. Only you see [them](pull-requests-with-ai.md#answers-prepared-by-an-ai), and GitHub gets nothing before you send it |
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
| `:report text` | Let an AI [turn the open page into sentences](reports.md#a-report-as-text), show them, or stop that |
| `:demo` | Slides about what was finished in the sprint. `:demo 2026-12-01 2026-12-14` takes other days |
| `:demo save` | Save the slides in a file. `:demo save demo.pptx` makes a PowerPoint file, `:demo save demo.md` a text |
| `:demo text` | Let an AI [write what is on the slides](reports.md#slides-for-a-demo), or stop that |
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
| Most terminals on macOS | `Alt` with any key | [Turn on Option as Alt](macos.md#keys-with-alt) |
| tmux | `Ctrl+b` | Press it twice, or use `PgUp` |
| A terminal in a browser | `Ctrl+w`, `Ctrl+t`, `Ctrl+n`, and in Firefox on Linux `Ctrl+q` | Set other keys for the panes, and `leave_terminal`. In a review, click `Ctrl+t` at the top |

For `leave_terminal`, Zellij also leaves you no `Ctrl` with `b`, `g`, `h`, `o` or `p`, and takes several keys with `Alt`. A function key is the safest choice, except `F12` in a terminal that drops down.

cruisectl can't always see that it runs in Zellij: not over SSH from there, and not in a tmux that you started before Zellij. It then shows `Ctrl+q`, so set `leave_terminal = "f12"` yourself.
