# Follow the agents

How to see what agents do by themselves, answer them, and take their work over.

![The steps of an agent on a story of the demo, with their time and cost](../assets/agent.png)

`:queue` lists the stories that agents build: which one needs you, which ones are at work, and which ones wait to begin. `J` and `K` change their order. `Enter` opens a story on its Agent tab.

## Keys for this work

| Key | What it does there |
|---|---|
| `a` | [Go on after a question](#answer-a-question) or a pause, or open the page where you decide |
| `C` | [Tell the agent what to do](#tell-the-agent-what-to-change), when it asks something or has finished |
| `P` | Pause the work, also before it has begun. A step that runs is cut short, and `a` lets the work go on |
| `t` | [Take over by hand](#take-over-by-hand), or hand the work back, each after a question |
| `S` | Open a shell in the work folder that you have taken over |
| `p` | [Send the pull request to the team](#send-it-to-the-team) |
| `r` | Check the story again while cruisectl asks whether it is ready, or have the planned checks tried again. Otherwise, have Copilot asked for a review again. Both after a question, because they can cost money |
| `A` | Go on without Copilot in this story, after a question |
| `O` | Call it good enough, once the rounds are used up and something important is still open. You see all of it first, and others can read your reason in the pull request |
| `x` | [Drop the work](#drop-the-work), or take a story that has ended off the list |

They work on the Agent tab, and most of them in `:queue` too. cruisectl tells you if you have to open the story first, for example to answer a question.

## Answer a question

If the agent asks you something, your answers stand below the question with their keys, the likeliest first. `Enter` or a double click gives the one under the cursor. `a` shows the whole question first.

In these cases, `a` opens a page where you decide:

- The agent has [weakened a check](agent-checks.md#weakened-checks).
- Two agents [can't agree on a finding](agent-checks.md#when-the-agents-disagree).
- The agent did nothing about [a note of yours](#notes-on-lines).
- The title or the description of the pull request is wrong.
- A merge [may lack something](agent-checks.md#decide-what-may-be-missing) of the main branch.
- A comment of an AI [waits for you](agent-checks.md#when-cruisectl-asks-you-first).
- The agents can't agree on a fault from a [trial of the app](try-the-app.md).

For other questions, `a` goes on with the work, after a question.

If you have logged in to GitHub as somebody else since you handed the story over, cruisectl asks whether the work goes on as that login.

## What the Agent tab shows

- **While a step runs:** how long it has run and may take, what the agent does, and when it last gave a sign. OpenCode only tells of a tool once that has ended, so until then you read "thinks or uses a tool". Not every program says during a step how much it has used.
- **For each step:** its time and price, what the agent had to settle, and how many comments and findings it says it has fixed or rejected
- **Below the steps:** the last run of the tests with what they couldn't reach, what you told the agent, the plan, and where the work folder is

A bar stands before each line that an agent or another program wrote. A story that has ended says what it has left behind, such as changes that nobody has committed.

## What shows that a criterion is met

The Overview tab shows in one row how far the story is, from the plan to the merge. `✗` means that something failed and the story went on all the same. `~` means that cruisectl doesn't know whether that step is done, for example because no command for the tests is set.

Below it, each acceptance criterion has what shows that it is met: a test, a line of the change or a check. The tab ends with the whole proofs. Criteria without one come first, with the reason, and then those that the second agent still disputes.

The second agent names the proofs. cruisectl compares them with the reviewed commit, with its own run of the tests and with what CI says. **A proof only says that this test passed. Whether it tests the right thing, you have to judge.**

### When a test counts

A test counts if the commit has it and a run names it as passed. It doesn't count in these cases:

- It was skipped, or the run was green but names no tests.
- A job of CI or the run here names it as failed, even if it passed elsewhere.
- cruisectl can't read the log of a job that failed or was cancelled. Then no test counts, since any of them may have failed there. A job that was cancelled before it began has no log, so start it again.
- The line of the log can also be about another test. A test in a script whose name another tool prints with a `✓` can't be told apart from it.
- It passed in the part of a very long log that cruisectl doesn't read. It reads only the end. If a job runs many thousands of tests, set `test` for the repo, so that the run here can show them.

After a new commit, or if somebody changes the text of a criterion, there is no proof until the next review. `Nothing to open` means that no file or log is known. If something else is open or couldn't be read, a sentence says so.

Python's unittest names its tests only with `-v`:

```toml
test = "python3 -m unittest -v -b" # -b keeps what a test prints away from its result; for Django, use -v 2
```

`-b` doesn't help if the test starts another program that prints something.

### Planned checks

If [checks were planned](agents.md#planned-checks) before the build, each criterion also shows its check and who agreed to it. Press `E` on a criterion to say yourself how to check it.

- `Not as agreed` with a `!` means that the proof is of another kind, or a run with another name. It still counts, but look at it. A test in another file is only mentioned.
- A proof also gets a `!` if the second agent named it without knowing the check, for example because you changed the check later.
- If the check is to look at something in the app, no agent can prove it. cruisectl asks you to look.
- A check is called planned, not agreed, if an agent named it after your answer or after an objection. Nobody else read it before the build.

The second agent gets the planned checks for its review. The pull request doesn't mention them.

### In the pull request

The pull request says for each criterion what shows it and where that was seen, those without a proof first. cruisectl writes this when nothing is left to do for the agent. A check that runs again later changes nothing there.

If the criteria of the story change after that, cruisectl writes it anew, but doesn't start another review. Once the pull request is ready for review, it leaves the text alone.

Tests, files and checks have the names that everybody can see on GitHub, also in a public repo. If such a name has something private in it, such as a secret, only the kind and the place are there.

## Take over by hand

After `t`, the agent does nothing more, and you can change, commit and test what you like in its work folder. The Agent tab shows where that is. It also says if the last step is still ending, or if a half-done merge has left marks of a conflict.

Add commits if you like, but don't amend, rebase or remove those that are there: cruisectl doesn't take a rewritten branch back.

To hand the work back, save and close what you have open there, and press `t` again. cruisectl then tests all that is in the folder, commits what isn't committed yet, looks for weakened checks, also in your changes, pushes, and has the change reviewed.

- **The agent doesn't go on with its plan.** Finish what is missing first, or tell the agent with `C` once it has nothing left to do. Only if you took over before an agent had begun, one plans and builds the story with what is in the folder.
- Files that look like a key or a login are left out of the commit, and the tests don't see them either. A new file over 5 MB is never committed by itself.
- cruisectl doesn't take the work back in the middle of a rebase, a merge or something else that Git has begun, or while a terminal is open in the folder.

## Tell the agent what to change

Press `C` and write what should change. If people can read the pull request already, cruisectl offers to make it a draft again and to move the story back to the column of the work, each with a question of its own.

`C` also works in the Changes tab, beside the work folder of the agent. `PgDn` and `PgUp` move a long question. An agent in a terminal [gets only your notes](agent-in-a-terminal.md#notes-for-the-agent).

If an answer of an agent doesn't have the form that cruisectl asked for, the agent tries again. If it stops for that, what you write with `C` only tells it how to answer, unless notes on lines go along. Write what should change in the code once that step is done.

### Notes on lines

Write notes in the Changes tab with `c`, as for a review. `C` then lists them, and they go along with your text or without one. `Shift+Tab` goes to the list, and `Space` or a click leaves a note out or takes it along. As long as there is no pull request, these are your notes on lines in the work folder.

- The agent gets each note with its file, its lines, their code and, on a pull request, the commit that you read. It can have 30 notes at once, with 40,000 characters in all.
- A note that went along is off your list. None of them gets to GitHub.
- If cruisectl can't find the lines any more because the code has changed, the note only goes along if you choose it.

The Agent tab shows what became of the newest 30 notes: the commit in which the agent changed something, or why it did nothing. That is only what it says. Its answers are only for you.

If the agent did nothing about a note or gave no clear answer, cruisectl asks you once the rest is pushed. On the page that `a` opens, `x` has the note done all the same, and `a` leaves it. Both ask for a `y` first, because the agent never comes back to a note that you leave. The work goes on once you have decided all of them.

## Send it to the team

When a pull request is clean, `p` [sends it to the team](pull-requests.md#from-a-branch-to-a-merge). The question before that names what you should know:

- criteria without a proof, those whose proof isn't the planned check, and those that you have to look at yourself
- weakened checks that you accepted
- comments and findings that you or the agent rejected, each with the reason, and those to which the second agent hasn't agreed
- parts that the story doesn't need, as the second agent sees it

You have to type `override` in two cases:

- The pull request isn't clean, or cruisectl isn't done with it. The question names every flaw and what is missing.
- The change has more lines than `most_lines` allows. The question says how many there are, how many are in generated files, and which files have the most.

Work that nobody has pushed doesn't go along, and while cruisectl is pushing, you can't send it. From your yes until GitHub has answered, the agent begins nothing new, so the team gets what the question showed. If the answer gets lost, cruisectl asks you before the next push, unless GitHub says that it's still a draft.

If a check that begins only then fails, or something else comes up, cruisectl asks you. It doesn't ask again about what was in that question.

## Drop the work

`x` first shows what is only on this computer. The agent then stops for good, and its branch and its work folder stay.

On a story that has ended, `x` takes the agent's work off the list. The question before that names what was only on your computer and where the work folder is. If something was left behind, open the story first.

## What agents noticed

`:noticed` lists what agents noticed outside of their stories, such as a bug in other code: the newest 300 notes. They change nothing for it. Notes about the same file, or that say nearly the same, are one row, and `Enter` shows all of them. On a single note, `Enter` opens the story that the agent worked on.

- `w` or `:new` makes a new story of the notes of a row, of at most ten. The form has their words above your template, and nothing goes to Jira before you create the story. If you have a draft about one of the notes already, that one opens.
- Once Jira has the story, cruisectl links it to the stories that the agents worked on, and the notes leave the list.
- `x` deletes the notes of the row, after a question.

The list also says if notes are missing, because an agent had more than five or cruisectl couldn't read them.

## How well agents get on

`:numbers` shows how many stories were merged, how many of them needed you, the rounds of fixes, the time and the cost of a story, why works stopped, and the agents, models and repos side by side.

It begins with all the time. `h` goes to this month and then to earlier ones, `l` to later ones, and `d` turns between this month and all the time. `Enter` on a repo or an agent shows only its numbers, and `Esc` goes back.

- Everything is counted on your computer from what cruisectl has noted itself, and nothing of it is sent anywhere.
- The time, the cost and the rounds are those of the story in the middle, so a single bad one doesn't change much. If two are in the middle, you see both.
- What nobody noted is `unknown`, never zero. If only some of it is known, the row says of how many stories, and what lacks a part is `at least` that much.
- With fewer than five finished stories, an agent or a repo is `too few to compare`.
- A story counts in the month in which it was merged. If you dropped it before and handed it over again, its numbers are about all tries together. `Cost of all` is what the tries cost that ended in this month.

`Corrected by the team` counts stories whose pull request needed people again after cruisectl had called it clean for the first time:

- **These count:** a commit, also one of yours, a comment on a line, a review that asks for changes, and something that you gave the agent to change, with `C`, with `s` on a comment, or by saying that a point has to be fixed after all
- **These don't:** merges, empty commits, bots and AIs, general comments that you don't give to the agent, because they can also be praise, and what somebody writes after the merge
- **It is `unknown`** if cruisectl found nothing but couldn't read all of it, if somebody has dismissed a review, because GitHub doesn't say what it had asked for, or if nobody can tell whether you or the agent has changed something
