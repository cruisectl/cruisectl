# Terminals

`:shell` opens a shell in the folder of one of your repos. It keeps running when you leave it or close cruisectl, and `:agents` lists it. `Enter` opens it again.

The last line says where your keys go:

- **TYPING to shell in api**: to that program. `Ctrl+q` leads out.
- If it says nothing of this kind: to cruisectl. `i` or `Enter` types again, and `Esc` goes back to the list.

| Key | While you don't type |
|---|---|
| `i` | Type in the terminal |
| `v` | Select several items |
| `V` | Select lines |
| `y` | Copy |
| `gs` | Open its story |

Moving, `/` and `n` work there as well, also in older lines. `o` opens a link or a web address after showing you where it leads, and `R` helps if a crashed program left the terminal in a mess.

Drag to select, and use the wheel to see older lines. A program that wants the mouse gets it while you type. A program can use your clipboard only after you allow it.

## Leave a terminal

`Ctrl+q` leads out, and so does `Ctrl+\` `Ctrl+n`. Press `Ctrl+q` twice within a second to send it to the program. In Zellij, `F12` does all this instead and is the key you see, because Zellij takes `Ctrl+q` to quit. If the window is too small to show anything, `:q` closes cruisectl here as well.

If a program needs `Ctrl+q`, choose another key at the top of your [settings file](settings.md#at-the-top-of-the-file): Ctrl or Alt with a key, or a function key.

```toml
leave_terminal = "f9"
```

Keys that a pasted text contains or that programs can't do without, such as `Ctrl+j` and `Ctrl+c`, are refused. If your terminal doesn't mark what you paste, only a control character that really is in the text can end typing. `Ctrl+\` `Ctrl+n` always works, unless [something else takes it first](keys.md#keys-that-other-programs-take).

## Panes and tabs

`:agents` can show several sessions, shells and stories side by side, so you can follow them at once. To see two of them:

1. Choose the first one in the list and press `Ctrl+w v`.
2. Go back with `Ctrl+w h`, choose the next one and press `Ctrl+w v` again.

The keys are those of Vim. Press `Ctrl+w` and look at the last line: it says what can follow. You may keep `Ctrl` pressed for the second key. The thick line stands above the pane that has the keys.

| Key | What it does with panes |
|---|---|
| `Ctrl+w h` or `Alt+h` or `Ctrl+w Left` | Left pane |
| `Ctrl+w j` or `Alt+j` or `Ctrl+w Down` | Pane below |
| `Ctrl+w k` or `Alt+k` or `Ctrl+w Up` | Pane above |
| `Ctrl+w l` or `Alt+l` or `Ctrl+w Right` | Right pane |
| `Ctrl+w w` | Next pane |
| `Ctrl+w W` | Previous pane |
| `Ctrl+w p` | Pane from before |
| `Ctrl+w v` | Split to the right |
| `Ctrl+w s` | Split below |
| `Ctrl+w n` | New pane below |
| `Ctrl+w q` or `Ctrl+w c` | Close the pane |
| `Ctrl+w o` | Close other panes |
| `Ctrl+w z` | Full screen and back |
| `Ctrl+w H` | Move the pane left |
| `Ctrl+w J` | Move the pane down |
| `Ctrl+w K` | Move the pane up |
| `Ctrl+w L` | Move the pane right |
| `Ctrl+w x` | Swap with next pane |
| `Ctrl+w >` | Wider pane |
| `Ctrl+w <` | Narrower pane |
| `Ctrl+w +` | Taller pane |
| `Ctrl+w -` | Shorter pane |
| `Ctrl+w =` | Equal panes |
| `Ctrl+w 1` | Panes in columns |
| `Ctrl+w 2` | Panes in rows |
| `Ctrl+w 3` | Panes in a grid |
| `Ctrl+w 4` | One large pane |
| `Ctrl+w t` | New tab for panes |
| `Ctrl+w T` | Pane to a new tab |
| `Ctrl+w g t` | Next tab of panes |
| `Ctrl+w g T` | Tab of panes before |
| `Ctrl+w a` | Choose this pane |
| `Ctrl+w b` | Type in chosen panes |

A number before a size key is the number of columns or rows. `:vs`, `:sp` and `:q` do the same as `Ctrl+w v`, `Ctrl+w s` and `Ctrl+w q`.

### What opens in a pane

`Ctrl+w v`, `Ctrl+w s` and `Ctrl+w t` open the session that you have chosen in the list. If none is chosen, or if you are in a session or a story, they ask what to open: another session, a new shell or the list. `Ctrl+w n` always asks.

The list, each session and each story are open only once. If you open one that is already in a pane, you go there. In a pane, `Enter` opens what is chosen in the list, `gs` opens its story, and `Esc` leads back to the list.

Closing a pane ends nothing: the session keeps running and stays in the list. On the last pane, `:q` leads back to the list of sessions, and from there it closes cruisectl.

### What a pane shows

The title says what runs there and how it is. **NEEDS YOU** marks one that waits for you. If two sessions have the same name, both get a number, such as **shell in api 2**, and keep it.

In a window with fewer than 100 columns, panes that lie side by side are shown one at a time, and all of them come back when the window grows.

### Change the pane while you type

While you type, `Ctrl+w` goes to the program. `Alt` with `h`, `j`, `k` or `l` goes to the pane on that side then as well, and you type on there. On a side without a pane, nothing happens and the program doesn't get the key either.

The program gets these keys if only one pane is on show. In tmux, in GNU Screen and over SSH it gets them too, because an `Esc` with an `h` soon after it can look like `Alt+h` there: press `Ctrl+q` first. Only a terminal that tells the two apart, such as Kitty, keeps the short way. On macOS, the keys with `Alt` [need a setting](macos.md#keys-with-alt) of your terminal.

If a program needs one of these keys, give `pane_left`, `pane_down`, `pane_up` or `pane_right` [another key](keys.md#your-own-keys) with `Alt`.

### Type into several sessions

Choose each with `Ctrl+w a` and turn it on with `Ctrl+w b`. As long as **TYPING to 3 sessions** is shown, all of them get your keys. It ends when one of them is out of view or has ended, when you go to another tab, and with cruisectl. A paste that could run something asks first and names all of them.

### Panes and the mouse

A first click chooses a pane. You can drag:

- a border, to resize
- a title, to move its pane
- a session from the list, to open it where you drop it. On the edge of a pane it gets a place of its own, and in the middle it takes the place of what is there, which keeps running. A session that is open in another pane moves.

`Esc` cancels.

### After a restart

Your panes and tabs are there again, without those whose program has ended. Nothing is started or typed because of that.

If the disk is slow, closing can take up to ten seconds, and `Ctrl+C` ends the wait. If your panes could not be saved, cruisectl says so in the shell. If the disk doesn't answer at all, you get the shell back once it does.
