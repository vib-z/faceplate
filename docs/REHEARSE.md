# Rehearse changes together

An agent can finish with a passing check while two changes together break the task. Rehearsal compares repeated observations of the same task across combinations. It reports a failing set when that set consistently differs and **every proper subset**, including the unchanged base, consistently matches. A larger set can pass again. The result concerns the readings you supplied. It does not identify a person at fault or prove a cause.

## Try the pickup example

Build from a checkout that includes `rehearse`.

```sh
cargo build --locked
./target/debug/faceplate rehearse --demo
./target/debug/faceplate rehearse --demo --html > pickup.html
./target/debug/faceplate --json rehearse --demo
```

Open `pickup.html` locally. The customer switches from North Pier to Fern Park. Turn off `compact-view`. The receipt is still wrong. Turn off either remaining change and the booking matches. The original checkout saves at 90 ms and books at 1,500 ms. The two branches move these to 1,100 ms and 350 ms respectively. Together they book before the new selection is stored.

These are recorded results from a **sample** app with a controlled clock. The switches look up the 16 saved readings in [demo.json](../src/rehearse/demo.json). The timing explanation is specific to this example. To refresh the checked-in report run `./target/debug/faceplate rehearse --demo --html > docs/site/rehearse.html` from the repository root.

## Compare your own data

Pipe a single JSON object to `faceplate rehearse`. Use `--json` for another tool or `--html` to write a self-contained interactive report. The Rust command reads observations and runs no branch code. Reports can contain branch names, commits and observed values. Keep sensitive information out of the input and check before sharing.

```sh
./target/debug/faceplate rehearse <<'JSON'
{
  "changes": ["save", "confirm"],
  "runs": [
    {"mask":0,"expected":"Fern","observed":"Fern"},
    {"mask":0,"expected":"Fern","observed":"Fern"},
    {"mask":1,"expected":"Fern","observed":"Fern"},
    {"mask":1,"expected":"Fern","observed":"Fern"},
    {"mask":2,"expected":"Fern","observed":"Fern"},
    {"mask":2,"expected":"Fern","observed":"Fern"},
    {"mask":3,"expected":"Fern","observed":"North"},
    {"mask":3,"expected":"Fern","observed":"North"}
  ]
}
JSON
```

- Give two to four distinct labels of up to 40 ASCII letters, digits, dots, underscores, slashes or hyphens. Start with a letter or digit. Optional `commits` lists full hex commit IDs in base, then change order.
- A mask sums the included changes' values in order (1, 2, 4, 8). Zero means the base alone. In the example, mask 3 combines save and confirm.
- Use the same expected value in every check. Compare short, exact strings (1 to 120 printable ASCII bytes with some non-space text). Avoid incidental timestamps and other noise. Maximum 512 attempts and 256 KiB per batch.
- For unavailable results, send e.g. `{"mask":3,"issue":"timeout"}`. Other reasons are `overlap`, `probe` and `unreadable`. A missing, incomplete or single reading leaves the result **unknown**. Conflicting observed values make it **unstable**. A reliable comparison needs at least two complete, identical readings and no missing attempts in the submitted group.
- In JSON, `cases` covers every mask. The `minimal` array lists masks with a consistent difference and matching proper subsets. Check individual states too. An empty array can mean uncertainty. Exit status indicates whether the report was produced, including reports with differences.

## Optional local Git example

[examples/rehearse.py](../examples/rehearse.py) collects readings from small, trusted Git branches on macOS or Linux with Python 3.9+ and Git. **This runs the command you give it as your user, once per attempt. Temporary directories provide no security isolation.** It inherits your environment, filesystem access and network. Use a disposable environment free of secrets. Review the command and all code, dependencies and Git configuration beforehand. Never point it at untrusted changes, live accounts, real orders or a test with external side effects.

In your sample repository root, use two to four local branches. The helper checks that the chosen base commit is an ancestor of each branch tip. Each label covers **every file difference** from that base, including any changes inherited through merges or stacked branches. Inspect each diff before attributing a result to a specific edit. If the base contains a local `check.mjs` and you have Node installed, try this in Bash or Zsh with the paths adjusted for your checkout.

```sh
set -o pipefail
python3 -I /path/to/faceplate/examples/rehearse.py main save confirm layout -- node check.mjs > trial.json
/path/to/faceplate/target/debug/faceplate rehearse < trial.json
```

Run a fixed, non-interactive check. It should exit zero and print one JSON object like `{"expected":"Fern","observed":"North"}` even when the values differ. A nonzero exit means the check itself failed. The helper accepts up to 4 KiB of output and waits up to 30 seconds per attempt. It runs each supported combination twice in a fresh directory, up to 32 invocations. Keep probes small and avoid background processes. The helper stops remaining processes in the probe's process group after each attempt. A detached process can escape that cleanup. Missing tools or invalid branch inputs can stop the batch.

The helper reads committed blobs at fixed local IDs, ignoring uncommitted changes. Use fully local repositories with regular tracked files (at most 4,096 files and 32 MiB per source tree). No symlinks, submodules, checkout filters, untracked dependencies or Git metadata are copied into the snapshot. Edits to the same path mark the combination unavailable, even if Git could merge the lines. This is a file overlay with no merging, conflict resolution or build setup. Keep the check independent of the changes you test. For more complex projects, collect readings in your existing isolated test system instead.
