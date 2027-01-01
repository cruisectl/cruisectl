# Windows

On Windows, cruisectl runs in WSL 2, the Linux that comes with Windows. Without WSL, Windows isn't supported. Agents work in the same sandbox there as on any Linux. They can't see your Windows drives or start Windows programs. If you give them a repo on a Windows drive, they see that one folder.

## Install

1. If you don't have WSL yet, open PowerShell, run this and restart Windows if it asks you to:

   ```
   wsl --install
   ```

   If you have it, `wsl --list --verbose` shows its version, which has to be 2.

2. Open Ubuntu, which has to be 24.04 or newer (`cat /etc/os-release` shows yours), and install what cruisectl needs:

   ```
   sudo apt update
   sudo apt install git build-essential rustup bubblewrap xdg-utils
   rustup default stable
   ```

3. [Install cruisectl](../README.md#install) there, with the same command as on Linux. If the shell doesn't find `cruisectl` afterwards, add `~/.cargo/bin` to your `PATH`.

## Where your repos belong

Keep them on the drive of Linux, such as in `~/work`, and not below `/mnt/c`. Git is many times slower on a Windows drive, and `chmod` can't keep your files private there.

## Tokens and logins

Ubuntu in WSL has no keyring at first, so cruisectl can't save a token. Put it into a variable before you start cruisectl, best from a password manager:

```
export CRUISECTL_JIRA_TOKEN="$(password-manager show jira)"
```

For GitHub, use the variable `CRUISECTL_GITHUB_TOKEN`, or the login of `gh`, which `gh` keeps in a plain file if there is no keyring. More is in [Setup](setup.md).

Git needs [a login of its own](setup.md#a-login-for-git), and a new Ubuntu has none. Without it, nothing can be pushed, also not the work of an agent.

## Keep a window open while agents work

Windows ends Ubuntu soon after you close its last window, and agents and shells end with it. So keep one Ubuntu window open. You can close cruisectl in it: agents go on in the background, as on any Linux.

Microsoft describes a setting that keeps Ubuntu running, [`instanceIdleTimeout`](https://learn.microsoft.com/windows/wsl/wsl-config).

## What is different

- **Links** open in your Windows browser with version 1.2 or newer of the package `xdg-utils`. `xdg-open --version` shows yours. Without it, cruisectl shows you the address.
- **Notifications** don't reach the desktop of Windows. The windows of cruisectl still show the news.
