import { useState } from "preact/hooks";

const samples = [
  { project: "billing-api", tool: "Claude Code", priority: "needs_you", reason: "Sample prompt", age: "1m", signal: "demo", guess: false },
  { project: "web-app", tool: "Codex", priority: "waiting", reason: "Sample turn ended", age: "3m", signal: "demo", guess: false },
] as const;

export function Board() {
  const [selected, select] = useState(0);
  const [view, show] = useState<"Terminal" | "JSON">("Terminal");
  const item = samples[selected]!;
  return (
    <section class="board mono" aria-label="Sample agent inbox">
      <header class="board__head">
        <strong>Agent inbox</strong>
        <span>Sample data</span>
      </header>
      <div class="board__list" role="group" aria-label="Select a session">
        <div class="board__row" aria-hidden="true">
          <span>Priority</span><span>Project</span><span>Reason</span><span>Ago</span><span>Agent</span><span>Signal</span>
        </div>
        {samples.map((row, i) => (
          <button type="button" class="board__row" aria-label={`${row.project}, ${row.tool}, ${row.priority === "needs_you" ? "Needs you" : "Waiting"}, ${row.reason}, last active ${row.age} ago`}
            aria-pressed={selected === i} onClick={() => select(i)}>
            <span>{row.priority === "needs_you" ? "Needs you" : "Waiting"}</span>
            <b>{row.project}</b><span>{row.reason}</span><span>{row.age}</span><span>{row.tool}</span><span>{row.signal}</span>
          </button>
        ))}
      </div>
      <p class="board__note">Times show last activity.</p>
      <div class="board__switch" role="group" aria-label="Session view">
        <strong>{item.project}</strong>
        {(["Terminal", "JSON"] as const).map((mode) => (
          <button type="button" aria-pressed={view === mode} onClick={() => show(mode)}>{mode}</button>
        ))}
      </div>
      <div class="board__detail" aria-live="polite" aria-atomic="true">
        {view === "Terminal" ? (
          <>
            <p class="board__caption">{item.tool} · last active {item.age} ago</p>
            <b>{item.reason}</b>
            <p>{item.priority === "needs_you"
              ? "Open the original session to review the prompt. Faceplate cannot answer it for you."
              : "Codex finished its turn. Read the reply in the original session before sending another instruction."}</p>
            <p class="board__signal">Signal: {item.signal} · Guess: {String(item.guess)}</p>
          </>
        ) : (
          <>
            <p class="board__caption">.agents.inbox[{selected}] · excerpt</p>
            <pre>{JSON.stringify(item, null, 2)}</pre>
          </>
        )}
      </div>
    </section>
  );
}
