# Memory for agents

How much memory of your computer an agent, a setup and the tests may take, and what happens when it isn't enough.

On Linux, these limits need systemd for your user. Without it, nothing limits the memory, and the Agent tab says so. [On macOS](macos.md#agents), cruisectl only looks once a second whether one run takes too much, and nothing limits all of them together.

## How much they get

| | Memory |
|---|---|
| An agent that works by itself, a setup or a run of the tests | half of your computer's |
| An agent that writes or tries the app, a setup or a run of the tests, if more is free when it starts | up to five eighths, and an eighth stays free |
| An agent with a model of Ollama | half, also if more is free, since the model needs memory too |
| One run with a higher `memory_gb` | up to three quarters |
| All of them together | three quarters at most, whatever you set |

None of them can use swap. An agent that runs programs is told its limit before it starts, because they show it the memory of the whole computer.

If one takes much, less is left for the others. If you start something large yourself, your computer can still run short. Set `memory_gb` for a repo to change the limit; a lower one avoids both:

```toml
[[repos]]
path = "~/work/web"
memory_gb = 8
```

On a few computers, systemd can only limit each run, but not all together. There, `memory_gb` can only lower the half, and two runs at once can take all of the memory.

## When the limit is reached

Linux ends one of the programs of the run. That often looks like code that doesn't compile, so cruisectl looks for it:

- **During failed tests, a setup or a start of the app,** or when an agent that tried the app saw something fail: no agent tries to repair anything. cruisectl asks you and names the limit. Go on to run it again.
- **While another agent worked:** the agent goes on, and the Agent tab says so.
- **If Linux ended the agent itself:** its step has failed, and the question about it names the memory. No agent starts again by itself after that.

Some desktops, such as those of Ubuntu and Fedora, also end a whole run if programs wait too long for memory. Too much can be running on your computer, or the run has reached its own limit. If cruisectl can't tell which, it names both. Older versions of systemd, such as that of Ubuntu 22.04, don't say that they did it, and then it looks like a failure of the run itself.

## Large Rust repos

They can need more, because Cargo compiles and links as many programs at once as your processor has cores. If you can't give more memory, let it do fewer at a time:

- for the tests, `test = "CARGO_BUILD_JOBS=2 cargo test"` in your settings
- for the agent, which builds too, `jobs = 2` under `[build]` in `.cargo/config.toml` of the repo
