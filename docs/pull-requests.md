# Pull requests

How to open, send and merge pull requests, and what holds them up. How to read and review them is on [a page of its own](review.md). An AI can [look at them first](pull-requests-with-ai.md).

## From a branch to a merge

1. `:pr` [opens a pull request](#open-a-pull-request) for your branch.
2. `p` [sends it to your team](#send-it-to-the-team).
3. A colleague [reviews it](review.md), and you [answer the comments](review.md#comments-on-a-pull-request).
4. `:merge` [merges it](#merge).

Before anything goes out, a question names the pull request and the commit, and what isn't clean or not known about it. A yes means that you want it anyway.

A review, a merge and `p` are for the commit you saw. If there is a newer one, nothing is sent.

## Pull requests and their stories

The board shows the open pull requests of a story, and `:work` those that wait for you. For each repo, cruisectl reads at most 100.

The sign on a card says whose turn it is, or else how the work stands. [Colors and signs](reference.md#colors-and-signs) lists all of them. Below the title stands why, if anything is going on, and whose story it is if it isn't yours.

A pull request belongs to the story whose key is in its branch, or else in its title. A key that is only in its text is a guess, marked with `~`. If an agent works on the story by itself, cruisectl also knows which pull request it has opened for that.

If the link is wrong, select the pull request in `:work` or open it, and type `:link`. It offers the stories of your board, "No story", and later also to let the branch and the title decide again. This changes nothing on GitHub.

## What a pull request waits for

The card of a story and the overview say how its open pull requests stand:

- `clean`: every check has passed, nothing conflicts, and no comment of an AI is open.
- `not clean`: something has to be fixed.
- `not proven`: cruisectl can't tell, for example because a check still runs or a required one never started.

The card shows the most important reason, the overview all of them. Whether GitHub would merge is on a line of its own, because a pull request can be clean and still need an approval.

- **A review by Copilot** only counts if it is about the newest commit and shows that Copilot has really looked at it. If it says that it couldn't, the overview shows its reason and the pull request doesn't become `clean`. You can still review and merge it yourself.
- **Of other AIs,** only their comments and the changes they ask for count. If only AIs have approved a pull request, the card and the question before a merge say so.
- **A workflow run that starts later on the same commit** and never gets a job, for example because its file is broken: a pull request can still say `clean`. cruisectl only notices such a run once you open the pull request.

If a review or an answer takes more than two days, cruisectl calls it late, such as `waiting for Lena, late`. Weekends don't count.

## Why a story is stuck

Press `W` on a story, a pull request, a run or an agent, or click with the right button and choose it there. In the demo, try it on `PAY-139` and on `PAY-151`.

You see everything that holds it up: checks that failed or didn't start, missing reviews, open comments, conflicts, agents that ask or have stopped, and rights that you lack. What you can do something about comes first, then what others have to do, then what passes by itself. Below the rows stands what to do next about the chosen one.

`Enter` or a click opens the cause, such as the failed run or the comment. If only GitHub knows the reason, its page opens in the browser.

The reasons come from Jira, GitHub, Git and cruisectl itself, never from an AI. A row with `~` names something that couldn't be read, so a reason can be missing. If nothing holds the story up, the list says so.

## Open a pull request

`:pr` opens a pull request for a branch that is on GitHub. In a story, it finds the branch by its key if a workflow has run there. With `story_key = false`, type the branch yourself.

The text comes from the template of the repo, and the pull request is a draft unless you choose otherwise.

## Send it to the team

`p` sends a pull request to the team: it is no draft any more, and the people and teams you name are asked for a review.

- **Reviewers:** for a draft that nobody was asked for yet, the form starts with those of your last pull request in the repo. It also names the owners of the changed files from `CODEOWNERS`, whom GitHub asks by itself, or says why they aren't known.
- **A big draft:** the question before it goes out says how many lines and files it has, and which files have the most. `:split` then [suggests how to split it](pull-requests-with-ai.md#a-pull-request-that-is-too-big). From which size on a change is big is up to you, see `most_lines` in the [settings of the repo](settings.md#branches-and-pull-requests).
- **Copilot:** you can ask it for a review too. That can cost money, so it has a field and a question of its own. If it is still busy with a review, GitHub doesn't begin a second one. You get the one that is running, with its own effort, and it can be about an older commit. If Copilot can't review, cruisectl says why.

### The story moves too

`p` also moves the story to where your team looks for reviews. The form says where that is, and you can choose to leave the story. The question before it names the move too, and whose story it is if it isn't yours. The story moves once GitHub is done. `u` takes the move back, but the pull request stays with the team.

cruisectl finds the place by its name, such as "In Review". If there is no such name, more than one, or one that may be for another review, the story stays where it is and the form says why. Then name the status or the column as `review_column` of the repo in your settings. That is one name for each repo, so a story of another Jira project whose statuses have other names stays too.

A story also stays if:

- the link between them is a guess
- it was moved somewhere else in the meantime
- Jira wants something for the move, such as a field. Press `p` again and name nobody: the pull request is with the team already, so only the story moves, and cruisectl shows you Jira's question. The same works after a colleague has sent the story back.

## Merge

`:merge` shows the commit, the branch it goes into, whether GitHub would merge it, and the ways the repo allows. You can change the title and the text that GitHub proposes. If they have an email address, such as the one of a co-author, the form says so, because it stays in the branch for good. A merge queue decides about these itself.

After the merge, cruisectl offers two things. It does neither by itself, and it forgets the offer if you close it before:

- to delete the branch
- to move the story to the last column, if this was its last open pull request, the link between them isn't a guess and it went into the default branch. For an issue on GitHub it doesn't offer that, because GitHub itself closes those that the pull request says it closes.

Some things to know:

- If the pull request goes into another branch by then, nothing is merged. GitHub can't check that itself, so a change in the last seconds before a merge can go unnoticed.
- cruisectl never merges past the rules of a repo, and not a pull request that is part of a stack. Do that in the browser.
- "In the queue" isn't merged. The log says what became of it.
- Where a deployment waits, `a` and `x` are about the deployment. The code is approved in the Changes tab.
