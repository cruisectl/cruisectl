# Reference

This page has the signs, the engine and the files. The [list of all pages](README.md) leads to keys, commands, agents and everything else.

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

These are the places on Linux, and [macOS has others](macos.md#files). The profile is `default` unless you choose one with `--profile`; the demo uses `demo`. What is in these files, and how to remove everything, is in [Data and access](data-and-access.md#how-to-delete-everything). Deleting the folders alone leaves your tokens in the keyring.
