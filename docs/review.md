# Review a pull request

How to read the changes, write notes on them, send a review and answer comments.

## Send a review

1. Open the Changes tab of the pull request.
2. `c` writes a note on the line under the cursor, or on the lines you selected with `V`. Your notes stay on this computer for now.
3. `a` approves, `x` asks for changes, and you can also choose only to comment. All of your notes go out in this one review.

Where no note is possible, such as on the name of a file, `c` writes a comment on the whole pull request instead, and the form says why. On your own pull request, GitHub only lets you comment.

One review of a pull request goes out at a time. If GitHub's answer to one got lost, the question before the next one says so first. Its notes stay until you or cruisectl have found out what became of it. A note that went out can only be changed on GitHub. If you still have it open here and write something else, that becomes a new note.

### If new commits came in between

Your notes move along with their lines. The form says how many have moved and which line each was on before.

A note only moves if the nearest lines with words or numbers around it show that it is the same place. If those have changed too, or other code reads the same, the note is listed without a line, and `Ctrl+t` puts it into the text. Check the lines before you send: cruisectl compares only the code, not what it means.

## The changes of a pull request

![The changes of a pull request of the demo](../assets/changes.png)

| Key | What it does |
|---|---|
| `)` and `(`, or `]c` and `[c` | Go to the next and to the previous change |
| `Enter` on the name of a file | Folds or unfolds it. Files with more than 400 changed lines and generated ones, such as lock files, begin folded |
| `Enter` on a comment | Goes to its conversation in the Review tab, where you can answer it |
| `d` | Shows [only what is new](#only-what-is-new), or everything again |
| `e` | Opens the file [in your own editor](#open-a-file-in-your-editor), at that line |
| `h` and `l` | Go to the next pull request or work folder, if the story has several |

A search looks into all files, also the folded ones. Comments stand below the line that they are about. Comments on code that has changed since are only counted at the file. That a file became executable isn't shown, because GitHub's list of files doesn't tell it.

### Only what is new

If commits came since you last looked, the tab says so, and `d` shows only what they changed. What you have seen is kept on this computer. A commit counts as seen once you press a key or use the mouse while its changes are in front of you, so what comes while you are away is still new when you are back.

If somebody has rewritten the branch, or GitHub no longer has the old commit, you see all changes and why. After a merge from another branch, files that the pull request itself doesn't change are left out and counted.

### Open a file in your editor

If one of your folders of the repo is at the commit that you see, `e` opens your own file, so you can change it. Otherwise, or if you have changed that line there, you get a read-only copy of the file as it is in that commit, and cruisectl says why. The copies are deleted about a day later, or when you log out of GitHub.

A file whose name has signs that can't be shown doesn't open, because another file could have nearly the same name.

cruisectl can tell the line to vi, Vim, Neovim, nano, micro, Emacs, Kakoune, Helix, VS Code, Zed, Sublime Text and some others. Other editors open the file at its start.

### Hidden characters

A line can have characters that nobody sees, and some of them make it look different from what it is. They are shown with a name where they stand:

- **characters that turn the direction of the text,** such as `<U+202E>`
- **blanks that only look like a space,** such as `<U+00A0>`, also where French and Japanese texts have them
- **the end of a line,** as `<U+000D>`, if only some of the lines there end like in files from Windows

Below the name of the file you see how many of its lines have some, also while it is folded. If its own name has hidden characters, or its old name after a move, it says so there too, but not where. A copy of the line is without hidden characters, and cruisectl says so. The blanks stay in it.

### Changes without a pull request

Before an agent's changes have a pull request, the tab shows what is new in its work folder since its branch left the main branch. That includes what isn't committed yet. While the tab is open, cruisectl looks again every half minute.

Below the changes it names the files that it doesn't show, and says why: they could hold a login, Git was told to skip them, or they are repos of their own, such as submodules. Files that Git ignores aren't shown, also if the agent has committed them.

A work folder isn't there while its repo has an open pull request of the story, because that shows its changes. After a merge, it is there only if its agent has gone on since. `d` and `e` need a pull request.

### Notes for an agent

`c` writes a note there too. If an agent has made the change, you can give your notes to it instead of GitHub:

- **In a terminal:** `C` [gives them to the agent](agent-in-a-terminal.md#notes-for-the-agent) that works there.
- **By itself:** it can get them [as soon as it has built something](follow-agents.md#notes-on-lines). If it is still at work, pause it first with `P` on the Agent tab.

A note stands below its lines, also when they move because the agent goes on. If the agent changes these lines, the note stands above the files instead, and goes back if the lines do. To change or delete a note, press `c` on it.

Notes stay even when the work folder is gone. If the agent goes on with another branch there, they stand above the files, below the name of their branch. Once the branch has a pull request, they wait there for your review.

## Comments on a pull request

The Review tab shows all comments by conversation: first those where somebody waits, then the answered ones, then the resolved ones. A conversation about a line shows the code that it is about. If that code has changed since, it is marked as outdated and shows the lines as they were. Comments of an AI are marked with "(AI)", yours with "(you)".

| Key | What it does |
|---|---|
| `Enter` | Folds a conversation or shows all of it |
| `c` | [Writes an answer](#answer) |
| `a` | [Resolves the conversation](#resolve), or opens it again |
| `x` | [Rejects a comment of an AI](#comments-of-an-ai). You have to say why |
| `s` | Gives a comment of a person to the agent that works on this pull request by itself, after a question that shows it. [More about that](agent-checks.md#give-it-the-comment-of-a-person) |

Hidden characters that turn the direction of the text, codes for the terminal and hidden letters are shown with a name, as [in the Changes tab](#hidden-characters). In code and in a suggestion, every hidden character has one. The names are only on your screen: neither an AI nor your answer gets them.

### Answer

A general comment has no conversation on GitHub, so the answer goes below the pull request. While you have a review on GitHub that you began and didn't send, GitHub takes no answers in conversations.

If you leave the form, it asks whether to keep your text. If GitHub's answer gets lost, cruisectl looks for your comment and doesn't send it a second time by itself.

### Resolve

`a` only resolves what you could read: if somebody has written there or changed a comment since, it changes nothing and tells you to look again. Opening a conversation again also takes back what you said here about its comments.

If GitHub doesn't let you resolve it, or there is nothing to resolve, `a` marks a comment of a person or an overview by Copilot as seen, so that it no longer counts under "Needs you". Press `a` again to take that back.

### Comments of an AI

Every comment of an AI has to be resolved or rejected before the pull request is `clean`. To have seen it isn't enough, except for an overview by Copilot. That you have seen or rejected a comment stays on your computer, and on GitHub nothing changes.

A comment waits for you again if:

- the AI changes its text later. In a conversation that is resolved on GitHub, cruisectl doesn't notice that.
- the AI writes something new in a conversation that you rejected, or that is resolved on GitHub. Reject it, or press `a` twice to open the conversation and resolve it once more. What a person writes in a resolved conversation doesn't open it again.
- the AI begins a new conversation with a comment that you have already rejected, unless it says exactly the same about the same line. Then your rejection counts there too, and taking it back does so for both.

GitHub doesn't say when a conversation was resolved, so cruisectl compares it with what it read before. It can't notice a comment that was already there when it first read the conversation as resolved. Of a conversation with more than 50 comments it reads only the first 50, so it can't notice newer ones once that is resolved.

### What an agent did about a comment

If an agent that works by itself has fixed or rejected the comment of an AI, `c` offers to say so on GitHub. The form opens with the text. Nobody sees it on GitHub until you send it, and then it stands there under your name, so read it first and change what you like.

- **Fixed:** the text names the newest commit in which the reviewer has seen the fix. That commit has to be in the branch of the pull request.
- **Rejected:** the text has the agent's reason, below "This stays as it is.". Your home folder, the work folder, the logins that cruisectl knows and, unless others may read it, the story are taken out first. A program can't notice everything. If that isn't possible, or cruisectl can't tell what is private, it offers nothing, and the reason stays with you.

Post it before you resolve the conversation with `a`: cruisectl doesn't offer it for a resolved one. As soon as you have written anything below the comment, `c` opens an empty form again, also if you wrote it before the fix.

For a general comment, the first line of the answer names the comment. Leave that line in: cruisectl knows by it that you have posted the answer. If two comments of the same AI begin with the same words, or cruisectl can't read all comments, it offers nothing.

To take back what the agent fixed or rejected, press `a`. In a conversation at a line of code, `a` resolves it on GitHub, so there press `x` and then `Ctrl+x`.
