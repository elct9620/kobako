# vshell

A bash-like shell for agents, written in mruby and run inside the sandbox
as one long-lived process. It answers the commands an agent reaches for to
explore a project, `ls`, `cat`, `grep`, and `find`, over a host directory
it can read but never change. It follows the shape of Vercel's
[just-bash](https://github.com/vercel-labs/just-bash): a virtual shell
handed to a model as its one `bash` tool.

```
host (*.rb)                           guest (guest/*.rb, one process)
Reline or the model ─ line ─> stdin ─> Lexer ─> Parser ─> Shell
       <── frame: status, stdout, stderr, cwd ── stdout ──┘
                                                  │
                         /workspace ─ Overlay ─┬─ Bind: the host directory (a)
                                               └─ Tmpfs: every write (b)
```

a. Read through, never written: the host directory stays as it was.
b. Lives in memory for as long as the Sandbox does.

## Running

`grep` needs Regexp, and `grep -i` the variant that folds case, so the
script runs the `regexp-unicode` Guest Binary from the release:

```bash
curl -L -o examples/vshell/kobako+regexp-unicode-0.35.0.wasm \
  https://github.com/elct9620/kobako/releases/download/v0.35.0/kobako+regexp-unicode-0.35.0.wasm
ruby examples/vshell/app.rb                    # type commands yourself
ruby examples/vshell/app.rb --dir ~/project    # another directory as /workspace
ruby examples/vshell/app.rb --agent            # ask a model that runs the shell
```

From a clone of the kobako repository, prefix with `bundle exec` so the
local kobako checkout is used. First launch downloads `kobako` and
`reline`, and `ruby_llm` with `--agent`.

| Flag | Default | Meaning |
|---|---|---|
| `--dir` | this directory | Host directory mounted at `/workspace` |
| `--wasm` | the downloaded variant | Guest Binary to run |
| `--timeout` | 600 | Wall-clock seconds one session may live |
| `--cpu-timeout` | 5 | Guest CPU seconds one session may spend |

`--agent` reads `OPENAI_API_KEY`, `OPENAI_BASE_URL`, and
`OPENAI_DEFAULT_MODEL` (default `gpt-5.4-mini`), as `codemode` does, so
any Chat Completions endpoint serves.

## Shell

```
vshell:/workspace$ grep -rn TODO . | head -n 5
vshell:/workspace$ cd src && find . -name '*.rb' | wc -l
vshell:/workspace$ echo draft > notes.txt; cat notes.txt
```

| Kind | Supported |
|---|---|
| Commands | `pwd` `cd` `ls -la` `cat -n` `head -n` `tail -n` `wc -lwc` `echo -n` `mkdir -p` `touch` `rm -rf` `help` |
| Search | `grep -inrvclF`, `find [path] -name -type f\|d` |
| Syntax | `'…'` `"…"` `\`, `\|`, `>` `>>` `<`, `&&` `\|\|` `;`, `#` |
| Statuses | 0 success, 1 failure or no match, 2 usage, 127 unknown command, 124 session ended |

At a terminal, Reline edits the line:

| Key or sight | What it does |
|---|---|
| Tab | Completes a command's name, or a path the shell can see, files written in memory included |
| As you type | Candidates drop down below the line |
| Colours | A known command green, an unknown one red, operators and quoted text apart |
| Prompt | The working directory, and the last status in red when a command failed |
| ↑ ↓ | Earlier lines |

Colour and the drop-down stay off when output is not a terminal or
`NO_COLOR` is set. A path with spaces or quotes may not complete.

## Session

The process holds the working directory, so `cd` carries from one line to
the next, as in a terminal. `timeout` and `cpu_timeout` count the whole
process, not one line, and only the guest's own work counts: a session
waiting for its next line spends no CPU.

| What happens | What the host does |
|---|---|
| A command fails | The guest reports its status; the session goes on |
| A file outgrows the memory limit | The process ends, as below |
| CPU time or wall-clock time runs out | The process ends, as below |
| The process ends | Exit 124 with the reason, then a new process in the same directory |

Files written survive a new process, since the Tmpfs belongs to the
Sandbox, not to the process.

## Against just-bash

| | just-bash | vshell |
|---|---|---|
| Runs in | the host's JavaScript runtime | a Wasm sandbox, in mruby |
| Between calls | only files persist | files and the working directory |
| Filesystem | in memory, overlay, or read-write | a host directory under an in-memory overlay |
| Commands | dozens, with variables, loops, and functions | the ones above, no variables or expansion |
| Limits | execution limits it counts itself | the sandbox's CPU, wall-clock, and memory caps |
