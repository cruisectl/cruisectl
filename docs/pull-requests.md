# Pull requests

How to read, review, send and merge pull requests, and what holds them up.

## Pull requests and their stories

The sign on a card says whose turn it is, or else how the work stands. [Colors and signs](reference.md#colors-and-signs) lists all of them. Below the title stands why, if anything is going on, and whose story it is if it isn't yours.

The board shows the open pull requests of a story, and `:work` those that wait for you. For each repo, cruisectl reads at most 100.

A pull request belongs to the story whose key is in its branch, or else in its title. A key that is only in its text is a guess, marked with `~`. If an agent works on the story by itself, cruisectl also knows which pull request it has opened for that. If that is wrong, select the pull request in `:work` or open it, and type `:link`. It offers the stories of your board, "No story", and later also to let the branch and the title decide again. This changes nothing on GitHub.

## What a pull request waits for

The card of a story and the overview say how its open pull requests stand:

- `clean`: every check has passed, nothing conflicts, and no comment of an AI is open.
- `not clean`: something has to be fixed.
- `not proven`: cruisectl can't tell, for example because a check still runs or a required one never started.

The card shows the most important reason, the overview all of them. Whether GitHub would merge is on a line of its own, because a pull request can be clean and still need an approval.

A review by Copilot only counts if it is about the newest commit and shows that Copilot has really looked at it. If it says that it couldn't, the overview shows its reason and the pull request doesn't become `clean`. You can still review and merge it yourself. Of other AIs, only their comments and the changes they ask for count. If only AIs have approved a pull request, the card and the question before a merge say so.

If a workflow run starts later on the same commit and never gets a job, for example because its file is broken, a pull request can still say `clean`. cruisectl only notices such a run once you open the pull request.

If a review or an answer takes more than two days, cruisectl calls it late, such as `waiting for Lena, late`. Weekends don't count.

## Why a story is stuck

Press `W` on a story, a pull request, a run or an agent, or click `W Why stuck` in the last line. In a small window that line may have no room for it. Then click with the right button and choose it there.

You see everything that holds it up: checks that failed or didn't start, missing reviews, open comments, conflicts, agents that ask or have stopped, and rights that you lack. What you can do something about comes first, then what others have to do, then what passes by itself. Each row names the check or the person, and since when, if anybody knows that. Below the rows stands what to do next about the chosen one.

`Enter` or a click opens the cause, such as the failed run or the comment. If only GitHub knows the reason, its page opens in the browser.

The reasons come from Jira, GitHub, Git and cruisectl itself, never from an AI. A row with `~` names something that couldn't be read, so a reason can be missing. If nothing holds the story up, the list says so.

In the demo, try it on `PAY-139` and on `PAY-151`.

## The changes of a pull request

![The changes of a pull request of the demo](../assets/changes.png)

The Changes tab lists the files and shows their lines. `)` and `(` go to the next and to the previous change, and so do `]c` and `[c`. Files with more than 400 changed lines and generated ones, such as lock files, begin folded. `Enter` on the name of a file folds or unfolds it, and a search looks into all of them.

A line can have characters that nobody sees, and some of them make it look different from what it is. They are shown with a name where they stand, such as `<U+202E>` for one that turns the direction of the text. So are blanks that only look like a space, such as `<U+00A0>`, also where French and Japanese texts have them. The end of a line has the name `<U+000D>` if only some of the lines there end like in files from Windows. Below the name of the file you see how many of its lines have some, also while it is folded. If its own name has hidden characters, or its old name after a move, it says so there too, but not where. A copy of the line is without hidden characters, and cruisectl says so. The blanks stay in it. That a file became executable isn't shown, because GitHub's list of files doesn't tell it.

Comments stand below the line that they are about. A resolved conversation takes one row, and a long one shows its first and its last comments. `Enter` on a comment goes to its conversation in the Review tab, where you can answer it. Comments on code that has changed since are only counted at the file.

If commits came since you last looked, the tab says so, and `d` shows only what they changed. `d` again shows everything. What you have seen is kept on this computer, for each pull request up to its newest commit. A commit counts as seen once you press a key or use the mouse while its changes are in front of you, so what comes while you are away is still new when you are back. If somebody has rewritten the branch, or GitHub no longer has the old commit, you see all changes and why. After a merge from another branch, files that the pull request itself doesn't change are left out and counted.

`e` opens the file under the cursor in your own editor, at that line. If one of your folders of the repo is at the commit that you see, your own file opens, so you can change it. Otherwise, or if you have changed that line there, you get a read-only copy of the file as it is in that commit, and cruisectl says why. While its engine runs, copies are deleted about a day later, and all of them when you log out of GitHub. A file whose name has signs that can't be shown doesn't open, because another file could have nearly the same name. cruisectl can tell the line to vi, Vim, Neovim, nano, micro, Emacs, Kakoune, Helix, VS Code, Zed, Sublime Text and some others. Other editors open the file at its start.

Before an agent's changes have a pull request, the tab shows what is new in its work folder since its branch left the main branch. That includes what isn't committed yet. While the tab is open, cruisectl looks again every half minute, because the agent can go on at any time. Below the changes it names the files that it doesn't show, and says why: they could hold a login, Git was told to skip them, or they are repos of their own, such as submodules. Files that Git ignores aren't shown, also if the agent has committed them.

`c` writes a note on the selected lines there too. It stays on this computer and stands below its lines, also when they move because the agent goes on. If the agent changes these lines, the note stands above the files instead, and goes back if the lines do. To change or delete a note, press `c` on it. Notes stay even when the work folder is gone. If the agent goes on with another branch there, they stand above the files, below the name of their branch. `C` [gives your notes to the agent](agent-in-a-terminal.md#notes-for-the-agent) that works there. One that works by itself can get them as soon as it has built something: if it is still at work, pause it first with `P` on the Agent tab. Once the branch has a pull request, your notes wait there for your review.

If a story has several pull requests or work folders, `h` and `l` go from one to the next. A work folder isn't among them while its repo has an open pull request of the story, because that shows its changes. After a merge, it is there only if its agent has gone on since. `d` and `e` need a pull request.

## Comments on a pull request

The Review tab shows all comments of a pull request by conversation: first those where somebody waits, then the answered ones, then the resolved ones. A conversation about a line shows the code that it is about. If that code has changed since, it is marked as outdated and shows the lines as they were. A suggestion is shown as a change. Comments of an AI are marked with "(AI)", yours with "(you)".

A comment can have characters that nobody sees and that make it look different from what it is. Those that turn the direction of the text, codes for the terminal and hidden letters are shown with a name where they stand, as in the Changes tab. In code and in a suggestion, every hidden character has one, and so have blanks that only look like a space. The names are only on your screen: neither an AI nor your answer gets them.

`Enter` folds a conversation or shows all of it. For the comment under the cursor:

- `c` writes an answer. A general comment has no conversation on GitHub, so the answer goes below the pull request. While you have a review on GitHub that you began and didn't send, GitHub takes no answers in conversations.
- `a` resolves the conversation, or opens it again. It only resolves what you could read: if somebody has written there or changed a comment since, it changes nothing and tells you to look again. Opening a conversation again also takes back what you said here about its comments. If GitHub doesn't let you resolve it, or there is nothing to resolve, `a` marks a comment of a person or an overview by Copilot as seen, so that it no longer counts under "Needs you". Press `a` again to take that back.
- `x` rejects a comment of an AI. You have to say why.
- If an agent that works by itself has fixed the comment of an AI, `c` offers to say so on GitHub. The form opens with the text, which names the newest commit in which the reviewer has seen the fix. Nobody sees it on GitHub until you send it, and then it stands there under your name, so read it first and change what you like. This needs the commit to be in the branch of the pull request. As soon as you have written anything below the comment, `c` opens an empty form again, also if you wrote it before the fix. Post it before you resolve the conversation with `a`: cruisectl doesn't offer it for a resolved one. For a general comment, the first line of the answer names the comment, and cruisectl knows by that line that you have posted it, so leave the line in. If two comments of the same AI begin with the same words, or cruisectl can't read all comments, it offers nothing.
- If the agent has rejected the comment, `c` offers its reason in the same way, below "This stays as it is.". Your home folder, the work folder, the logins that cruisectl knows and, unless others may read it, the story are taken out first. If that isn't possible, or cruisectl can't tell what is private, it offers nothing, and the reason stays with you. A program can't notice everything. If it doesn't fit into the window, the form says how many rows are below.
- What an agent has fixed or rejected, you can take back: with `a`, or in a conversation at a line of code with `x` and then `Ctrl+x`, since `a` resolves it on GitHub there.
- `s` gives a comment of a person to the agent that works on this pull request by itself, after a question that shows it. [Checks and comments on GitHub](agent-checks.md#checks-and-comments-on-github) says more.

That you have seen or rejected a comment stays on your computer, and on GitHub nothing changes. Every comment of an AI but such an overview has to be resolved or rejected before the pull request is `clean`; to have seen it isn't enough. If the AI changes the text of a comment later, what you said about the old text no longer counts. In a conversation that is resolved on GitHub, such a change isn't noticed.

An AI can begin a new conversation with a comment that you have already rejected. If it says exactly the same about the same line, your rejection counts there too, and taking it back does so for both. If the line has moved or changed since, or the words differ, the comment waits for you again.

If the AI writes something new in a conversation that you rejected, or that is resolved on GitHub, that waits for you again. Reject it, or press `a` twice to open the conversation and resolve it once more. GitHub doesn't say when a conversation was resolved, so cruisectl compares it with what it read before. It can't notice a comment that was already there when it first read the conversation as resolved. Of a conversation with more than 50 comments it reads only the first 50, so it can't notice newer ones once that is resolved. What a person writes in a resolved conversation doesn't open it again.

If you leave the form, it asks whether to keep your text. If GitHub's answer gets lost, cruisectl looks for your comment and doesn't send it a second time by itself.

## From a branch to a merge

`:pr` opens a pull request for a branch that is on GitHub. In a story, it finds the branch by its key if a workflow has run there. With `story_key = false`, type the branch yourself. The text comes from the template of the repo, and the pull request is a draft unless you choose otherwise.

To review one, open its Changes tab. `c` writes a note on the line under the cursor, or on the lines you selected with `V`. Where no note is possible, such as on the name of a file, `c` writes a comment on the whole pull request instead, and the form says why. Your notes stay on this computer until `a` or `x` sends them all in one review: `a` approves, `x` asks for changes, and you can also choose only to comment. On your own pull request, GitHub only lets you comment. If an agent has made the pull request, you can also give your notes to it, [in its terminal](agent-in-a-terminal.md#notes-for-the-agent) or [if it works by itself](follow-agents.md#send-it-to-the-team-or-back-to-the-agent), and nobody reads them on GitHub.

If new commits came in between, your notes move along with their lines, and the form says how many have moved and which line each was on before. A note only moves if the nearest lines with words or numbers around it show that it is the same place. If those have changed too, or other code reads the same, the note is listed without a line, and `Ctrl+t` puts it into the text. Check the lines before you send: cruisectl compares only the code, not what it means.

`p` sends a pull request to the team: it is no draft any more, and the people and teams you name are asked for a review. For a draft that nobody was asked for yet, the form starts with the reviewers of your last pull request in the repo. It also names the owners of the changed files from `CODEOWNERS`, whom GitHub asks by itself, or says why they aren't known. If a draft is big, the question before it goes out says how many lines and files it has, and which files have the most. `:split` then [suggests how to split it](pull-requests-with-ai.md#a-pull-request-that-is-too-big). From which size on a change is big is up to you, see `most_lines` in the [settings of the repo](repos.md#settings-of-a-repo). You can ask Copilot too. That can cost money, so it has a field and a question of its own. If Copilot is still busy with a review, GitHub doesn't begin a second one. You get the one that is running, with its own effort, and it can be about an older commit. If Copilot can't review, for example because it isn't switched on for the repo or its quota is used up, cruisectl says why.

`p` also moves the story to where your team looks for reviews. The form asks Jira or GitHub where that is and says so, and you can choose to leave the story. The question before it names the move too, and whose story it is if it isn't yours. The story moves once GitHub is done. `u` takes the move back, but the pull request stays with the team. cruisectl finds the place by its name, such as "In Review". If there is no such name, more than one, or one that may be for another review, the story stays where it is and the form says why. Then name the status or the column as `review_column` of the repo in your settings. That is one name for each repo, so a story of another Jira project whose statuses have other names stays too. A story also stays if the link between them is a guess, if it was moved somewhere else in the meantime, or if Jira wants something for the move, such as a field. In the last case, press `p` again and name nobody: the pull request is with the team already, so only the story moves, and cruisectl shows you Jira's question. The same works after a colleague has sent the story back.

`:merge` shows the commit, the branch it goes into, whether GitHub would merge it, and the ways the repo allows. You can change the title and the text that GitHub proposes. If they have an email address, such as the one of a co-author, the form says so, because it stays in the branch for good. A merge queue decides about these itself. After the merge, cruisectl offers to delete the branch. It also offers to move the story to the last column, if this was the last open pull request of the story, the link between them isn't a guess and it went into the default branch. It does neither by itself, and it forgets the offer if you close it before. It doesn't offer to move an issue on GitHub, because GitHub itself closes those that the pull request says it closes.

Some things to know:

- Before anything goes out, a question names the pull request and the commit, and what isn't clean or not known about it. A yes means that you want it anyway.
- A review, a merge and `p` are for the commit you saw. If there is a newer one, nothing is sent. The same goes for a merge if the pull request goes into another branch by then. GitHub can't check that branch itself, so a change in the last seconds before a merge can go unnoticed.
- cruisectl never merges past the rules of a repo, and not a pull request that is part of a stack. Do that in the browser.
- One review of a pull request goes out at a time. If GitHub's answer to one got lost, the question before the next one says so first. Its notes stay until you or cruisectl have found out what became of it. A note that went out can only be changed on GitHub. If you still have it open here and write something else, that becomes a new note.
- "In the queue" isn't merged. The log says what became of it.
- Where a deployment waits, `a` and `x` are about the deployment. The code is approved in the Changes tab.
