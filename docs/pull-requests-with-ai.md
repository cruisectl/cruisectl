# Pull requests with an AI

An AI can look at a pull request before you review it, suggest how to split it, prepare answers to comments, and suggest rules for a repo.

## Hints for a review

`:hints` in the Changes tab lets an AI look at the pull request before you review it. A right click there has it too. Before anything is sent for the first time, cruisectl asks you and names the program. [Data and access](data-and-access.md#what-is-sent-to-whom) says what it gets. `:hints` again stops it, and until you type it, no AI looks at anything.

The hints then stand above the files: what the pull request does, which criteria of the story seem done or missing, and where to look closely. `Enter` or a double click on such a place goes to its line, and the same words stand below that line in the changes. Nothing goes to GitHub, and only you see the hints.

On such a place, or on its words below the line:

- `c` turns the hint into a note on that line. The form opens with the words of the AI, so change them until they say what you mean. A hint without a line, for example about a whole file, goes into the text of your review instead. There you choose the verdict yourself.
- `x` puts the hint away, and one row stays above the files. `x` on that row brings it back. Beside a hint, `x` asks for changes as always.

GitHub gets your words only with your review, like every other note, and nothing there says that they began as a hint.

They are no review. The AI sees only the changed lines and those around them, so it can be wrong, and a pull request without a risky place can still have a mistake. What it didn't get, such as a file that looks like a login, is listed below the hints.

If new commits came since, the hints say so and no longer stand at the lines. `c` still turns one into a note if cruisectl finds its line in the new changes, and says so if it can't. `:hints` looks again.

## A pull request that is too big

`:split` in the Changes tab asks an AI how a pull request could become several smaller ones. A right click there has it too. It works like `:hints`: cruisectl asks you before anything is sent for the first time, `:split` again stops it, and only you see the answer. [Data and access](data-and-access.md#what-is-sent-to-whom) says what the AI gets.

The answer stands above the files. It names the parts in the order in which they could go to the team, with their files, how many lines they change and which criteria of the story they meet. It can also say that the pull request should stay one. If two parts change the same file, nobody knows yet which lines belong to which of them, so the size is a range, such as "9 to 16 changed lines". Files and criteria that are in none of the parts are named at the end.

`:split change` lets you change the parts, and a right click on them does too. Each part stands there with its files. Choose a row with the arrow keys, then:

- `J` and `K` move a part down or up. They move a file into the next part or the one before, and past the last part into none of them.
- `r` gives a part another title, and `m` joins it with the one after it.
- `x` drops a part, or takes a file out of it. Files that are in none of the parts then are listed at the end, so you can still move them into one.
- `o` brings back what the AI proposed.

Each part should need only those above it. cruisectl doesn't check that.

`Enter` keeps your parts, for you only. There are always at least two, and at least two of them have files. If you ask with `:split` again, cruisectl asks first, because a new proposal replaces your changes. Without your yes, your parts stay as they are.

cruisectl changes nothing on GitHub and doesn't split the pull request for you. The AI sees only the changed lines and those around them, and nobody has checked that each part works without the later ones. If new commits came since, it says so, and `:split` asks again.

## Answers prepared by an AI

`:answers` in the Review tab of your own pull request lets an AI prepare an answer to each comment of a colleague that waits for you. A right click there has it too. Before anything is sent for the first time, cruisectl asks you and names the program. [Data and access](data-and-access.md#what-is-sent-to-whom) says what it gets. `:answers` again stops it, and until you type it, no AI reads the comments.

What it says then stands below each comment, and only you see it. Nothing goes to GitHub by itself. It is one of these:

- A draft of an answer. With the cursor on it, `c` opens the form with this text. The AI has changed no code for it, and it can be wrong, so change it until it says what you mean. Nobody sees it on GitHub until you send it, and then it stands there under your name. On the comment itself, `c` opens an empty form as always.
- What it would change in the code. Nothing is changed yet.
- That only you can answer, and why.
- That nobody waits for an answer there, for example after thanks.

`x` puts what is under the cursor away, and one row stays. `x` on that row brings it back. Once you have answered on GitHub, what the AI said about the comment is gone. General comments share one place there, so after an answer to one of them, what the AI said about the others stays under "Answered" until you have answered them too or put it away.

If somebody has written there since, or the pull request has new commits, the page and the form say so, and `:answers` asks again. What the AI didn't get, such as lines that look like a key, is named too. It doesn't get comments of other AIs and of bots to answer.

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
