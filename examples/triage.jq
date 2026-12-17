# One summary per Faceplate snapshot or follow line. Never forward free text.
def withheld($status):
  {status: $status, counts: null, first: null};

def counter:
  if type == "number" and . >= 0 and . == floor then . else null end;

def coverage:
  (if type == "object" then . else {} end)
  | {scanned: (.scanned | counter), omitted: (.omitted | counter),
     unknown: (.unknown | counter), read_errors: (.read_errors | counter)};

def known($values):
  . as $v | if any($values[]; . == $v) then $v else null end;

def top:
  {id: (.id | if type == "string" and test("^s-[0-9a-f]{16}\\z") then . else null end),
   tool: (.tool | known(["Claude Code", "Codex"])),
   priority: (.priority | known(["needs_you", "possible", "waiting"])),
   signal: (.signal | known(["demo", "file", "rex"])),
   guess: (.guess | known([true, false])),
   reason: (.reason | known(["Question pending", "Plan review requested", "Approval requested",
     "Quiet tool, no result", "Turn ended", "No recent activity", "Sample prompt",
     "Sample turn ended", "Rex reports blocked", "Rex reports error", "Rex reports done",
     "Rex reports idle"]))};

def summary:
  [.sources[]? | select(.id == "agents")] as $sources
  | $sources[0] as $s
  | .agents.inbox as $rows
  | if .agents.redacted != true then withheld("unredacted")
    elif (.sources | type) != "array" or ($sources | length) != 1 then withheld("unavailable")
    elif $s.error != null or $s.freshness == "failed" then withheld("failed")
    elif $s.freshness == "stale" or $s.freshness == "very_stale" then withheld("stale")
    elif ($s | has("error") | not) or $s.freshness != "fresh" or $s.has_data != true or ($rows | type) != "array"
      then withheld("unavailable")
    else
      ($s.from == "made-up agent sessions (--demo)") as $demo
      | (if $demo then null else .agents.coverage | coverage end) as $c
      | {status: (if $demo then "demo"
                  elif $c.scanned == null or $c.scanned < ($rows | length) or
                       $c.omitted != 0 or $c.unknown != 0 or $c.read_errors != 0 then "partial"
                  elif $c.scanned == 0 then "no_sessions"
                  elif $rows == [] then "empty"
                  else "ready" end),
         coverage: $c,
         counts: (reduce $rows[] as $r ({needs_you: 0, possible: 0, waiting: 0};
           if has($r.priority) then .[$r.priority] += 1 else error("invalid priority") end)),
         first: (if $rows == [] then null else $rows[0] | top end)}
    end;

try summary catch withheld("unavailable")
