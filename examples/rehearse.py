"""Run one trusted, local, read-only probe on combinations of small Git branches.

python3 -I /path/to/rehearse.py main a b [c] [d] -- node check.mjs | faceplate rehearse
The probe prints one JSON object with string fields "expected" and "observed".
No checkout, merge or shell. This is NOT a sandbox. Review all code before running it.
"""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess as sp
import sys
import tempfile

# Keep the example bounded. Reject trees that cannot be faithfully overlaid.
MAX_TREE = 32 * 1024 * 1024
MAX_FILES = 4096


def git(*args, data=None):
    return sp.check_output(["git", "--no-replace-objects", *args], input=data, timeout=30,
                           env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0"})


def tree(commit):
    files = {}
    size = 0
    for row in git("ls-tree", "-rlz", commit).split(b"\0"):
        if not row:
            continue
        header, path = row.split(b"\t", 1)
        mode, kind, oid, count = header.split()
        if kind != b"blob" or mode not in (b"100644", b"100755"):
            raise ValueError("use regular files, without symlinks or submodules")
        name = path.decode("utf-8")
        if any(part.lower() in ("", ".", "..", ".git") for part in name.split("/")):
            raise ValueError("unsupported path in tree")
        size += int(count)
        if size > MAX_TREE or len(files) >= MAX_FILES:
            raise ValueError("use a small sample repository (4096 files, 32 MiB max per tree)")
        files[name] = (oid, mode, int(count))
    return files


def materialise(files, root):
    # Read committed blobs directly. No checkout hooks, smudge filters or .git directory.
    names = sorted(files)
    request = b"".join(files[name][0] + b"\n" for name in names)
    result = git("cat-file", "--batch", data=request)
    pos = 0
    created = set()
    for name in names:
        oid, mode, size = files[name]
        header = oid + b" blob " + str(size).encode() + b"\n"
        if not result.startswith(header, pos):
            raise ValueError("unexpected blob in snapshot")
        pos += len(header)
        target = root / name
        # Reuse exactly spelled directories only. Let mkdir reject aliases on
        # case-insensitive or Unicode-normalising filesystems.
        parent = root
        for part in name.split("/")[:-1]:
            parent = parent / part
            if parent not in created:
                parent.mkdir()
                created.add(parent)
        # 'xb' also refuses to overwrite a different name on case-folding volumes.
        with target.open("xb") as output:
            output.write(result[pos:pos + size])
        target.chmod(0o700 if mode == b"100755" else 0o600)
        pos += size + 1


def unique(items):
    if len(dict(items)) != len(items):
        raise ValueError("duplicate observation keys")
    return dict(items)


def probe(files, command):
    with tempfile.TemporaryDirectory(prefix="faceplate-") as path:
        try:
            materialise(files, Path(path))
        except (FileExistsError, NotADirectoryError, IsADirectoryError):
            return {"issue": "overlap"}
        # Keep tool chatter and raw errors out of the report. The probe must be non-interactive.
        with tempfile.TemporaryFile() as out:
            with sp.Popen(command, cwd=path, start_new_session=True, stdin=sp.DEVNULL,
                          stdout=out, stderr=sp.DEVNULL) as child:
                try:
                    if child.wait(timeout=30):
                        return {"issue": "probe"}
                except sp.TimeoutExpired:
                    return {"issue": "timeout"}
                finally:
                    # The leader can exit while its helpers are still running.
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
            out.seek(0)
            data = out.read(4097)
        try:
            if len(data) > 4096:
                raise ValueError()
            pair = json.loads(data.decode(), object_pairs_hook=unique)
            if not isinstance(pair, dict) or set(pair) != {"expected", "observed"}:
                raise ValueError()
            if not all(isinstance(s, str) and re.fullmatch(r"[ -~]{1,120}", s) and s.strip() for s in pair.values()):
                raise ValueError()
            return pair
        except (ValueError, RecursionError):
            return {"issue": "unreadable"}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("base")
    parser.add_argument("branches", nargs="+")
    args = sys.argv[1:]
    if args in (["-h"], ["--help"]):
        parser.print_help()
        return
    if "--" not in args or args.index("--") == len(args) - 1:
        parser.error("specify a trusted probe after --")
    split = args.index("--")
    options = parser.parse_args(args[:split])
    refs = [options.base] + options.branches
    if len(set(refs)) != len(refs) or not 3 <= len(refs) <= 5:
        parser.error("give a base and two to four distinct local branches")
    if git("rev-parse", "--show-prefix").strip():
        parser.error("run from the repository root")
    commits = []
    for name in refs:
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._/-]{0,39}", name):
            parser.error("use short plain local branch names")
        ref = "refs/heads/" + name
        git("check-ref-format", ref)
        commits.append(git("rev-parse", "--verify", ref + "^{commit}").decode().strip())
    base = tree(commits[0])
    changes = []
    for tip in commits[1:]:
        git("merge-base", "--is-ancestor", commits[0], tip)
        other = tree(tip)
        changes.append({key: other.get(key) for key in base.keys() | other.keys()
                        if base.get(key) != other.get(key)})
    runs = []
    for mask in range(1 << len(changes)):
        files = base.copy()
        touched = set()
        for index, change in enumerate(changes):
            if not (mask & (1 << index)):
                continue
            if touched.intersection(change):
                runs.append({"mask": mask, "issue": "overlap"})
                break
            touched.update(change)
            for key, value in change.items():
                if value is None:
                    files.pop(key, None)
                else:
                    files[key] = value
        else:
            for _ in range(2):
                runs.append({"mask": mask, **probe(files, args[split + 1:])})
    print(json.dumps({"changes": options.branches, "commits": commits, "runs": runs}))


if __name__ == "__main__":
    try:
        main()
    except (sp.SubprocessError, ValueError, OSError) as error:
        sys.exit("Rehearsal stopped. Check local branch ancestry, tracked files and probe path. " +
                 type(error).__name__)
