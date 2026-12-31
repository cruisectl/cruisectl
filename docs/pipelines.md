# Pipelines

How to watch runs of GitHub Actions, find out why one failed, and approve deployments.

![The runs of the demo, those that need you first](../assets/pipelines.png)

## Find a run

`:pipelines` lists the runs, those that need you first. The Checks tab has those of a story. Type `/` to filter:

| Filter | What it shows |
|---|---|
| `/@lena`, `/@me` | Runs of the pull requests of one person, or of yours |
| `/api deploy main` | Runs with these words in the repo, the workflow or the branch |
| `is:failed`, `is:waiting`, `is:running`, `is:passed` | Runs in that state. Several of them show all that fit one |

Cancelled runs and those that passed before today aren't in the list.

The Checks tab says what started each run, for example `push`, `pull request`, `by hand` or `by schedule`. `:pipelines` says so in the details of a run. A running job names the step it is at.

## Start, repeat or cancel a run

- `:run` starts a workflow and asks for what it needs.
- `r` runs the failed jobs, all of them or a single one again, on the same commit as before.
- `x` cancels the run.

## Why a run failed

On a failed run in the Checks tab, `Enter` shows why it failed, with the lines of the log around the message. `Enter` again shows the whole log of the step, where `/` searches. Of a run that isn't over yet, you see the steps that are done.

On a run that has begun and didn't fail, `Enter` lists its jobs, and `Enter` on a job shows its log. `Esc` closes these pages.

If cruisectl finds the names of the failed tests in the log, it also says in which other runs the same tests failed. It compares only with runs whose failure it has read since the engine started, so "in none of them" doesn't mean that a test never failed before.

## Approve a deployment

On a run that waits for an approval, `a` approves and `x` rejects it. You see the run and its attempt, the commit, who started it and who may approve. To approve, you type the name of the environment. For environments in the setting [`quick_environments`](setup.md#settings-for-github), a yes is enough.

Before you answer, you see what is new for the environment: the commits since the last deployment to it that worked. `PgDn` shows more. cruisectl warns you if:

- commits that are there now would be gone
- a later deployment failed or still runs
- GitHub calls the last one inactive

If GitHub doesn't tell, it says so. The Checks tab shows the same.
