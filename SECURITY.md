# Security

`faceplate` reads data from MCP servers, commands and files, and can run actions you define. This is the model it follows, and how to tell us when it fails.

## What runs without asking

Nothing that could change anything.

- **MCP tools.** A tool whose server marks it `readOnlyHint: true` runs without asking. Any other tool asks y/N in the UI first, and is refused in `--print`, `--json` and any run without a terminal. `--no-call` sends no `tools/call` or `resources/read` at all.
- **Commands (`exec` sources).** The first time a dashboard would run a command you have not confirmed, it shows one prompt with every such command: the folder it runs in, the program's full path as found on `PATH`, and each argument in quotes, with tabs, newlines and invisible characters written out. `y` works only after every line of the prompt has been on screen, and only while the prompt is wide enough to draw every character of it: a narrower one says to make the window wider. A yes is remembered in `~/.config/faceplate/read-only.json` for exactly that program path, those arguments and that folder; any change asks again. Commands run without a shell, from the spec's folder, with no stdin and a 20 second limit. A spec that names a program or argument that looks like a write (`rm`, `send_*`, `delete`, ...) is refused when it loads. `--print`, `--json`, `--follow` and `dash check` never run a command you have not confirmed.
- **MCP servers a board starts (`command = [...]`).** Starting one runs a program, so it asks exactly as a command does, in the same prompt and before it first starts: the folder, the program's full path as found on `PATH`, and each argument in quotes, with the same rule that `y` works only after every line has been on screen, and only while the prompt is wide enough to draw every character of it: a narrower one says to make the window wider. It starts from the spec's folder, as shown. The yes is stored as its own kind in `read-only.json`: a command's yes never starts a server and a server's yes never runs a command. Any change to the program, arguments or folder asks again. `--print`, `--json`, `--follow` and `dash check` never start a server you have not confirmed. An action's server starts only after the action's y/N, which shows its command. Servers at a `url` and claude.ai connectors start nothing locally and are unchanged. A server you name yourself on the command line (`faceplate connect -- CMD`, `faceplate save NAME -- CMD`) is your own command and does not ask.
- **What a yes covers (commands and servers alike).** A yes is for a pathname, not for a file's contents: if the program file, or a symlink on the way to it, is replaced, faceplate does not notice and the yes still holds. The question is asked when a command or server you have not confirmed would first run or start; a board that opens on fresh cached data may ask only at its next refresh. `y` saves exactly the commands, servers and tools the prompt showed and nothing else; anything still unconfirmed when the answer comes stays blocked with "not confirmed". A folder or program path that is not valid UTF-8 cannot be shown or remembered exactly, so it never runs, asks nothing and fails with its reason; the same holds for a `HOME` that is not UTF-8 under a program written `~/...`, and a board that reads the agent sessions does not open from a path that is not UTF-8. A yes given before the rename, under `~/.config/rex-mcp-view`, still holds now that the folder is `~/.config/faceplate`: only its folder and program path move to the new name, and every argument must match byte for byte. An action whose server cannot be prepared runs nothing and fails with that reason.
- **Files (`file` sources)** are read, never written. A path filled in from a board filter must stay inside the board's folder.
- **claude.ai connectors** refresh through `claude -p` allowed to use only that one tool. The panel shows the raw tool result, never the model's retelling, and the UI says each refresh costs a Claude call.

## Actions

An action runs only from its key or button, after a y/N that shows the exact tool and its final arguments (and the command that starts its MCP server, when it has one), or the exact program and arguments. Never during a refresh, never in `--print` or `--json`, never without a terminal.

## Untrusted content

Everything a server returns is treated as untrusted. MCP App HTML is never rendered or run. Control characters are stripped before drawing. Images are shown only from raster `data:` URLs, never from file paths. Result depth and size are capped (depth 6, 200 items per list, 4000 characters per string).

## Secrets

No OAuth yet. `faceplate` never reads secret, token or `.env` files. Saved views and dashboard sources refuse arguments, URLs and commands that look like secrets, and the refusal names where, never the value. Caches under `~/.cache/faceplate/` hold real results, so they are written readable by you alone (mode 0600).

## Reporting a problem

If you find a way to make `faceplate` run, call or write something without the prompts above, read a secret, or execute server content, please report it privately: open the repository's **Security** tab and choose **Report a vulnerability**. Please do not open a public issue for it. Include the spec or server output that shows it, and what you expected. We will reply within a week.
