#!/usr/bin/env bash
[[ ${CLAUDE_CODE_REMOTE:-} == true ]] || exit 0
cd "${CLAUDE_PROJECT_DIR:?}" || exit 1

exec python3 -I - 3<&0 <<'PYTHON'
import fcntl, hashlib, json, os, signal, subprocess, sys, tempfile
from pathlib import Path

with os.fdopen(3) as stream:
    event = json.load(stream)
session = event.get("session_id")
active = event.get("stop_hook_active")
if not isinstance(session, str) or not session or not isinstance(active, bool):
    sys.exit("Invalid Stop event")

# Keep retry counts private even when TMPDIR is shared.
directory = Path(tempfile.gettempdir()) / f"faceplate-stop-{os.getuid()}"
directory.mkdir(mode=0o700, exist_ok=True)
info = directory.lstat()
if directory.is_symlink() or info.st_uid != os.getuid() or info.st_mode & 0o077:
    sys.exit("Unsafe Stop state directory")
key = hashlib.sha256(os.fsencode(os.getcwd()) + b"\0" + session.encode()).hexdigest()
command = ["python3", "gallery/sim.py", "--check"]
with (directory / key).open("a+") as state, tempfile.TemporaryFile() as log:
    fcntl.flock(state, fcntl.LOCK_EX)
    state.seek(0)
    attempts = int(state.read() or 0) if active else 0
    if attempts >= 3:
        sys.exit(0)

    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=log,
                          stderr=subprocess.STDOUT, start_new_session=True) as check:
        try:
            failed = check.wait(timeout=10) != 0
        except subprocess.TimeoutExpired:
            os.killpg(check.pid, signal.SIGKILL)
            print("Check timed out after 10 seconds", file=sys.stderr)
            failed = True

    state.truncate(0)
    if failed:
        state.write(str(attempts + 1))
        log.seek(max(0, log.tell() - 3000))
        print("python3 gallery/sim.py --check failed (repair %d/3)" % (attempts + 1), file=sys.stderr)
        print(log.read(3000).decode(errors="replace"), file=sys.stderr)
        sys.exit(2)
PYTHON
