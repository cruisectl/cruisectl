# Reference

The signs, the engine, updates and the files. [Problems](problems.md) says what to do if something doesn't work, and the [list of all pages](README.md) leads to everything else.

## Colors and signs

cruisectl uses the colors of your terminal. If the terminal shows at least 256 colors and says how yours look, those that are too pale on your background are mixed with the color of your text until they are easier to read. Some, such as tmux, only say how the text and the background look. There, cruisectl uses its own red, green, magenta and cyan that you can read on your background.

cruisectl asks for the colors when it starts, so start it again after you change the colors. To see no colors, set `NO_COLOR=1`.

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

## Updates

Stop the engine before you update cruisectl, with `cruisectl stop`. The new version starts its own.

### If you forget it

The engine of the version before goes on. The new version offers to restart it as soon as nothing runs in it: no session, no shell, no agent, no AI and no change on its way. If it can't see that, it says how to stop the engine yourself. If the two versions can't talk to each other, it can't see what agents do there, so it asks at once: `Enter` keeps the engine and quits, `y` restarts it. Agents that work by themselves go on after the restart, sessions and shells end.

### Go back to an older version

If a new version changes the database, it first makes a copy of it in the same folder, such as `cruisectl.db.before-v19`. The number is the version of the new database. If the disk is full or the change fails, your data stays as it was, and the version from before still opens it.

An older cruisectl doesn't open a newer database. It says so and, if there is a copy that it can open, shows the command that puts the copy in place. By hand, it goes like this:

1. Stop the engine: `cruisectl stop`.
2. Install the older version, with [the command for another version](install.md#another-version-or-folder) or [with Cargo](install.md#with-cargo) and its tag. Homebrew only has the newest one. If you have cruisectl from there, run `brew uninstall cruisectl/tap/cruisectl` first.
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

### Before you go back

- What cruisectl saved after the date of the copy isn't in it, such as the log of your actions, your sessions, and links between pull requests and stories. What is in Jira and GitHub already stays there.
- Work of agents that wasn't over at that time goes on from where it was then, even if the newer version has done the next steps already. This can cost money again.
- The copy has only the database. Drafts of stories, changes, comments and logged time are files of their own. If you changed one with the newer version, the older one may not open it. Then it says so and leaves the draft alone.
- The copies can hold stories of your company. They stay until you log out of Jira, or of GitHub if your stories are issues there, or connect another account. cruisectl never deletes the newer database that you put aside, also not when you log out, so delete it and the files beside it yourself when you no longer need them.

### Use the newer data again

Stop the engine and install the newer version. Then do the same the other way round: put `cruisectl.db` and the files beside it aside under a new name, and give the three files with `.newer` their old names back. What you did with the older version isn't in them. If you don't do this, the newer version goes on with the older data.

## Files

| What | Where |
|---|---|
| Settings | `~/.config/cruisectl/<profile>.toml` |
| Data, logs and your panes | `~/.local/share/cruisectl/<profile>/` |
| Socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

These are the places on Linux, and [macOS has others](macos.md#files). The profile is `default` unless you choose one with `--profile`; the demo uses `demo`. What is in these files, and how to remove everything, is in [Data and access](data-and-access.md#how-to-delete-everything). Deleting the folders alone leaves your tokens in the keyring.
