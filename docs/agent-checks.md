# How the change of an agent is checked

What happens with the change of an agent that [works by itself](agents.md), until it is ready for your team:

1. Before a push, cruisectl looks for [weakened checks](#weakened-checks).
2. A second agent [reviews the change](#the-review). If you want, [Copilot on GitHub](#copilot-on-github) does too.
3. [Conflicts](#conflicts-with-the-main-branch) with the main branch are solved.
4. The first agent repairs [checks that fail on GitHub](#checks-that-fail-on-github), and fixes or rejects the [comments of AIs](#comments-on-github).
5. If you have set it up, an agent [tries the app](try-the-app.md) at the end.

This repeats until nothing important is open or the rounds are used up. For most decisions, `a` on the Agent tab opens a page.

**Every commit takes all that has changed in the work folder,** also what you changed there yourself, but nothing that Git ignores. Then it is pushed, and cruisectl can't take it back. Move away what doesn't belong in the pull request, such as notes or a password, before you go on or tell the agent something.

## Weakened checks

If the agent has weakened a check, nothing is pushed, and cruisectl asks you. These count:

- a test that is gone or skipped
- a lint rule that is off
- a change to a file that decides what is checked, such as a workflow, or a `build.rs`, which Cargo runs before the tests
- a change to a file that a workflow, a script of the checks or your command for the tests names, also by its folder or by a file with the same name. It can be a part of the check, or just what is checked, so the page says where that name is.

**It can't find everything.** The look says nothing about changes that it takes for harmless: ordinary comments, the same content written in another way, a newer version of an action, a higher limit for coverage, new or newer packages in a manifest such as `package.json`, and templates for issues and pull requests.

### Decide about them

`a` on the Agent tab opens a page that shows each change, with the texts before and after. Hidden characters have a name there, such as `<U+200B>`.

- `→` and `←` go from one to the next, and `PgDn` and `PgUp` move a long one.
- `a` accepts the change. You have to read it to its end and write why, in at most 300 characters. Others can read that in the pull request.
- `x` has all of them undone.

If a change is too large to show all of it, the page says so, because your yes counts for the rest too. An accepted change isn't asked about again, but another one at the same place is.

### Changes below `.github`

Other pull requests that change a file there are `not proven`, because the change can weaken the checks and nobody has judged it. For the commit that the agent has pushed, this look and your answers count instead. It is `not proven` again in these cases:

- The agent has a newer commit that isn't pushed yet.
- Somebody else pushes.
- The pull request goes to another branch than the main one.

## The review

After the push, a second agent reviews the commit. It always starts a new conversation, and it only reads, in a copy that is deleted afterwards.

It gets the story, the changes, the title and the description of the pull request, the result of the tests, and what earlier reviews have found, with what was said about it. It hears neither the plan nor what the first agent says about its work. The changes of very large files are left out and named, so that it reads the files themselves.

The first review reads the whole change. Each later one looks at the earlier findings and at what has changed since, so that the reviews come to an end. It reads the whole change again if the title, the description or the criteria of the story have changed, or if cruisectl can't tell what has changed since.

If the answer of the reviewer isn't complete, cruisectl asks for the review once more, and then you. If GitHub gives no answer before the review begins, cruisectl looks again every few minutes, and asks you after about an hour.

### Who reviews

If your settings allow another program than the one that wrote the code, that one reviews, otherwise the same one. Choose it yourself with `reviewer`:

```toml
[[repos]]
path = "~/work/web"
reviewer = "claude"
```

- The program needs a login for agents too. If you don't want to log in there, name the other one as the `reviewer`.
- GitHub Copilot CLI only reviews what it wrote itself, if your settings allow no other program.
- `"copilot"` means the one on GitHub, which doesn't replace this review.

### What it finds

A finding is important in these cases, and the reviewer decides by this rule:

- A criterion isn't met.
- A user or a colleague would notice it.
- Somebody can lose data or money, or can see or do what they may not.
- A test only pretends.
- The title or the description of the pull request is wrong or leaves out something important.

The first agent has to fix the important findings or say why one is wrong. Less important ones go along if there is something else to do, but no agent starts for them alone.

The reviewer also names what the pull request changes although the story doesn't need it. This counts as less important. The first agent takes these parts out when it fixes something else, or says what needs them. It doesn't hear of them any more once you have told it something after handing the story over, or have taken the work over, since it could take out what you wanted.

The Review tab shows all findings above the comments from GitHub: first what is open, then what is fixed, taken back or left by you. `Enter` shows all of a finding or folds it. Nobody can answer there, since GitHub has these findings only as a summary in the text of the pull request.

### When the agents disagree

If the first agent rejects a finding, the reviewer looks at its reason. If it doesn't agree, you decide, on the page that `a` opens on the Agent tab. It shows what each of the two says:

- `x` has the finding fixed.
- `a` leaves it for a reason of at most 300 characters, which others can read in the pull request.

The work goes on once you have decided all of them. Your decision counts more than what any agent says. An agent can't settle a finding by itself.

If something is still open once the rounds are used up, cruisectl asks you. Let the agent go on, tell it what to do, or press `O` on the Agent tab to call it good enough. Then no agent works on these findings any more, and the pull request names them with your reason.

### A wrong description

If only the title or the description of the pull request is wrong, the first agent writes its part of the description anew, once for each commit, and the reviewer looks at it. The agent can't change the title or what others have written.

For that, it gets the whole description, also what people and bots have written there. **cruisectl doesn't ask you about those words first, not even in a public repo.** The agent may only read the files then, and the logins that cruisectl knows are taken out.

cruisectl asks you if the reviewer still doesn't agree, if the agent finds no other words, if somebody has changed the agent's part on GitHub, or if the pull request isn't a draft any more. Correct it on GitHub and press `x` on the page that `a` opens: the reviewer looks at it once more. `a` leaves the finding for a reason.

## Copilot on GitHub

With `copilot_review`, cruisectl also asks Copilot on GitHub for a review of every commit that it pushes, and waits for it before it calls the pull request ready. **Each review can cost money.** If a repo has several folders, all have to set it, and the cheapest one counts. The form that hands a story over and the Agent tab say whether Copilot is asked.

To switch it off, remove the line from your settings, or press `A` for one story. What was asked before can still cost money, and its comments still count.

Each commit gets one request, and `r` sends another one. If somebody else has asked already, or Copilot is at it, cruisectl waits for that first. If no review comes, the work goes on with the one of the second agent. The Agent tab says why, and the pull request says that Copilot hasn't reviewed it.

| What happens | What cruisectl does |
|---|---|
| GitHub refuses, because you have no quota left or Copilot isn't switched on | It isn't asked any more for this story, until you press `r` |
| Copilot says that it couldn't do the review | This commit gets none, and the next one asks again |
| Copilot says that it met an error | One more request goes out |
| GitHub is busy | It asks a few more times, with at least ten minutes in between |
| GitHub refuses without a reason that cruisectl knows | One more request goes out, then this commit gets none |
| The review doesn't show that Copilot has read the change | cruisectl asks you and sends nothing by itself |
| GitHub's answer to a request gets lost | cruisectl looks for the request and doesn't send it again. If it can't find out, it asks you |

## Conflicts with the main branch

If the pull request conflicts with the main branch, cruisectl merges the main branch into it, and the same agent solves the conflict.

Before the merge is committed, cruisectl looks whether it lacks something that the main branch has changed. If so, the agent hears what, at most twice, and puts it back or says why the merge is right without it. **What the agent leaves out isn't committed without your yes,** whatever its reason is.

cruisectl can only compare lines, so it also asks about good solutions, such as one line that now does what both sides wanted.

### Decide what may be missing

`a` on the Agent tab opens a page that shows for one file after the other what it may lack:

- `a` says that the file is fine as it is. If the merge doesn't have the file at all, the page says so, and a yes deletes it.
- `x` has the agent put it back.
- You can also put it back in the work folder yourself, and then go on there.

The merge goes on once you have decided all files. Your yes counts only for the file as the page has shown it. If not all of it has room there, the page says so, and you find the file in the work folder.

Once you have gone on after a question or have handed the work back, the agent hears nothing more of what the merge lacks, unless you press `x`, or `C` and tell it what to do. You can have left something out on purpose, so cruisectl asks you instead.

The description of the pull request names the files and the number of lines that you have agreed to leave out, and so does the question before you send it to the team. It says nothing about a file that only has something added beside the lines of the main branch.

### If a file can't be compared

`a` tries it again. If that never works and the merge is right, end it by hand:

1. Note the commit that the page names.
2. Drop the work with `x` on the Agent tab. The work folder stays.
3. Commit all files there.
4. Run `git merge -s ours` with that commit. Don't take the newest one of the main branch instead, or what others have changed since is lost.

### A merge that is half done

If a story ends or you take it over during a merge, the merge waits in the work folder, and the Agent tab says so. `Enter` there opens a page that shows how far it is and which files both sides had changed. You can end the merge there once the work is over. If you have taken the story over, drop the work first.

- **`u` undoes it,** after a question. All files go back to how they were before the merge, and commits that were made since then leave the branch. What would be gone is kept first, and the page lists it afterwards. `git diff HEAD` with its number in the work folder shows what is in it. Files that Git ignores, or that look like a key, stay as they are.
- **`a` says that you have sorted it out by hand.** cruisectl then forgets the merge and changes no file. If something is still open, such as marks of a conflict, files that may lack something, or files that aren't committed yet, it names that first and asks.

If somebody writes to a file while cruisectl ends the merge, it puts what they wrote beside that file, and names it until you say that you have read it.

## Checks that fail on GitHub

The agent that built the story also repairs checks that fail. It gets parts of their logs, without the logins that cruisectl knows.

There is no log of a check that isn't a run of GitHub Actions, such as the one of SonarQube. No agent starts for it alone. cruisectl asks you, names these checks and shows the address of the first one. You can:

- press `C` and tell the agent what to fix
- go on with `a` once they have passed. As long as one fails, `a` asks you again.
- mark the pull request as ready on GitHub and go on, if a check can't pass. Then your team has it, and cruisectl asks once more whether to leave it so.

After each push, cruisectl gives GitHub 10 minutes to start the checks. If a commit got none, for example because Actions are switched off in the repo, it doesn't wait for those of the next commits either. Since nothing has checked the change then, it asks you at the end and doesn't call the pull request ready. Once a check shows up, it waits for them again.

## Comments on GitHub

The agent has to fix or reject open comments of AIs, such as Copilot. The reviewer then looks at what it says about each. Once the reviewer agrees, cruisectl notes that at the comment, on your computer only. Nobody gets an answer on GitHub unless you send one, and [`c` offers a text for that](pull-requests.md#comments-on-a-pull-request).

This holds for the text that the reviewer has read. If the AI changes its comment, it's open again. After each new commit, the reviewer looks whether the fix is still there. You can take the decision back too: a fixed comment is open again then, and for a rejected one cruisectl asks you what to do.

**The agent is told not to follow orders in comments, but it can be misled.** In a public repo, look at its changes with that in mind before you merge.

### When cruisectl asks you first

Everybody can write in a public repo, and somebody can get a bot to repeat their words. So these comments wait for you, on the page that `a` opens on the Agent tab:

| Comment of an AI | Why |
|---|---|
| Somebody who may change the repo has answered it, or GitHub doesn't tell whether they may | They can want something else than the AI |
| Its thread has more than the 50 comments that cruisectl reads | It could miss an answer |
| Somebody else than its author and you has changed it the last time, or GitHub doesn't say who | It still has the name of the AI |
| In a public repo: it is of a bot that is neither Copilot nor named in `ai_reviewers` | Nobody has said that you trust the bot |
| In a public repo: somebody who isn't known to be allowed to change the repo has written in the thread before it, or before its last change | The bot can repeat their words |

If GitHub doesn't tell whether a repo is public, it counts as public. If you name the account of a person in `ai_reviewers`, cruisectl still asks, unless they may change the repo.

On the page, `x` has the comment fixed, and `a` leaves it for a reason. It shows up to 4,000 characters of the comment, and an agent gets no more. Your yes counts for the text that you have read: if the comment changes, cruisectl asks again. A review that is needed meanwhile goes without the comment. An answer also counts for a comment in which the same AI says the same about the same line again.

The page shows up to ten answers, those of people who may change the repo first, and says how many are missing. Once you have the comment fixed, the agent gets the answers of those people along with it. If a new answer comes while cruisectl asks you, the page doesn't show it. cruisectl asks about it next if you have the comment fixed, but not if you leave it.

### If you have answered on GitHub

If you have answered in the same thread after the others and after the last change of the comment, and cruisectl could read all of it, it doesn't ask. The agent gets your answer, and has to reject the comment if you say that it should stay as it is. It can misread that. So if it calls such a comment fixed, the step on the Agent tab shows the comment and the newest answer: look whether the change is right.

People who may change the repo can also change your answer. Then it doesn't count as your word any more, and cruisectl asks you.

### What cruisectl can't notice

- A bot that you trust answers somebody with a comment on the whole pull request or in a new thread.
- Somebody deletes their words after the bot has repeated them.
- An AI changes its comment again after somebody else did, because GitHub names only the last one.
- Somebody answers only after a comment is settled. cruisectl doesn't ask then.

In a public repo, the agent doesn't get the answers of people who may not change it. The step shows the newest ones instead. In a private repo, cruisectl doesn't ask about bots, also if a comment is from the time when the repo was public.

### Give it the comment of a person

The agent gets no other comment of a person unless you pick it: press `s` on it on the Review tab. The question shows who wrote it and the text as the agent gets it, up to 4,000 characters. The agent doesn't hear the name.

It changes the code if it agrees, and otherwise cruisectl asks you. If a step runs, the agent gets the comment after it. If the agent has asked you something, giving it a comment answers that. It can have 10 of them open at once.

On a comment of an AI, or if no agent works on this pull request, `s` starts an agent in a terminal as everywhere else.

## Changes that no agent made

If an earlier try has left files half done, the agent finishes them first or takes back what it knows to be from that try.

If the folder has changes that no agent can have made, none starts for these fixes, and cruisectl asks you. Undo them and go on, or press `C` and tell the agent to add them to the pull request. If you go on without that, an agent can start after all, and they can be pushed too.
