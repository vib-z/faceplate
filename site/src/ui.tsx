import { IconCheck, IconCopy } from "@tabler/icons-preact";
import { useEffect, useRef, useState } from "preact/hooks";

/** Every icon on the page comes from Tabler Icons, drawn at one stroke weight to match the thin pane borders. */
export const ic = { size: 15, stroke: 1.75, class: "ic", "aria-hidden": "true" } as const;

export interface Kind { kind: string; group: string; line: string; title: string; toml: string; check: boolean; rows: number; html: string }
export interface Recipe { file: string; name: string; title: string; what: string; panels: number; html?: string; rows?: number; needs?: string[] }
/** What the large view shows: a capture and what is known about it. */
export interface Shot { name: string; group: string; line: string; html: string; cols: number; toml?: string; check?: boolean; file?: string }

/** Copies on click. The viewer's frame may refuse the clipboard, so a refusal says what to do instead. */
export function Copy({ text, label = "Copy", cls = "" }: { text: string; label?: string; cls?: string }) {
  const [said, say] = useState("");
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    try { await navigator.clipboard.writeText(text); say("Copied"); }
    catch { say("Select and copy"); }
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => say(""), 1600);
  };
  const Icon = said === "Copied" ? IconCheck : IconCopy;
  return <button type="button" class={`btn ${cls}`} data-copy onClick={copy} aria-live="polite"><Icon {...ic} />{said || label}</button>;
}

/** A shell command with its prompt and a Copy button. */
export function Cmd({ lines, copy, primary }: { lines: string[]; copy?: string; primary?: boolean }) {
  return (
    <div class="cmd">
      <pre>{lines.map((l, i) => <span class={lines[i - 1]?.endsWith("\\") ? "cmd__l" : "cmd__l cmd__l--p"}>{l.split(/(?<=\S) (?=\S)/).map((w, j) => <>{j ? " " : ""}{w.length > 32 ? w : <span class="nw">{w}</span>}</>)}{"\n"}</span>)}</pre>
      <Copy text={copy ?? lines.join("\n")} cls={primary ? "btn--primary" : ""} />
    </div>
  );
}

/**
 * A capture as faceplate drew it. The markup comes from docs/site/build.py, which escapes the terminal's
 * text and wraps it in colour spans, so it is ours to insert. The type scales so `cols` cells fill the width.
 */
export function Screen({ html, cols, rows, clip }: { html: string; cols: number; rows?: number; clip?: number }) {
  const tall = clip && rows && rows > clip;
  return (
    <div class="scrbox" style={{ "--cols": cols, "--clip": clip }}>
      <div class="scr" data-clip={clip ? (tall ? "tall" : "fit") : undefined}><pre dangerouslySetInnerHTML={{ __html: html }} /></div>
    </div>
  );
}

/** A terminal window around one of the two recordings. They were recorded dark, so the window is dark in both themes. */
export function Term({ title, children }: { title: string; children: preact.ComponentChildren }) {
  return (
    <figure class="term">
      <figcaption class="term__bar"><span class="term__dots" aria-hidden="true"><i /><i /><i /></span><span class="term__title">{title}</span></figcaption>
      {children}
    </figure>
  );
}

const esc = (s: string) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!);
/** TOML with three colours: table headers, keys and strings. Enough to scan a spec; not a parser. */
export function Toml({ text }: { text: string }) {
  const html = text.split("\n").map((raw) => {
    const l = esc(raw);
    if (/^\s*\[/.test(l)) return `<span class="t-h">${l}</span>`;
    if (/^\s*#/.test(l)) return `<span class="t-c">${l}</span>`;
    const str = (v: string) => v.replace(/("(?:[^"\\]|\\.)*")/g, '<span class="t-s">$1</span>');
    const kv = /^(\s*[\w.-]+)(\s*=)(.*)$/.exec(l);
    return kv ? `<span class="t-k">${kv[1]}</span>${kv[2]}${str(kv[3]!)}` : str(l);
  }).join("\n");
  return <pre class="toml" tabIndex={0} dangerouslySetInnerHTML={{ __html: html }} />;
}

/** The large view: one capture, its TOML, and the keys a terminal user would try. */
export function Lightbox({ shots, at, go, close }: { shots: Shot[]; at: number; go: (i: number) => void; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const s = shots[at]!, n = shots.length;
  const step = (d: number) => go((at + d + n) % n);
  useEffect(() => { ref.current?.showModal(); }, []);
  const key = (e: KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "ArrowRight" || e.key === "l") { e.preventDefault(); step(1); }
    else if (e.key === "ArrowLeft" || e.key === "h") { e.preventDefault(); step(-1); }
    else if (e.key === "c" && s.toml) ref.current?.querySelector<HTMLButtonElement>("[data-copy]")?.click();
  };
  return (
    <dialog ref={ref} class="lb" data-wide={s.cols > 80 || undefined} aria-label={`${s.name}, larger`} onClose={close} onKeyDown={key}
      onClick={(e) => { if (e.target === ref.current) ref.current?.close(); }}>
      <div class="lb__box">
        <header class="lb__head">
          <h3><span class="mono">{s.name}</span> <small>{s.group}</small></h3>
          <button type="button" class="btn" onClick={() => ref.current?.close()}>Close <kbd>esc</kbd></button>
        </header>
        <div class="lb__body">
          <div class="lb__scr"><Screen html={s.html} cols={s.cols} /></div>
          <div class="lb__side">
            <p>{s.line}</p>
            {s.toml && (
              <div class="lb__toml">
                <div class="lb__tomlbar">
                  <span class="mono">{s.name}.toml</span>
                  {s.check && <span class="ok mono"><IconCheck {...ic} /> passes dash check</span>}
                  <Copy key={s.name} text={s.toml} label="Copy TOML" />
                </div>
                <Toml text={s.toml} />
              </div>
            )}
            {s.file && <p class="mono file">{s.file}</p>}
          </div>
        </div>
        <footer class="lb__foot mono">
          <button type="button" class="btn" onClick={() => step(-1)} aria-label="Previous"><kbd>←</kbd> prev</button>
          <button type="button" class="btn" onClick={() => step(1)} aria-label="Next">next <kbd>→</kbd></button>
          <span class="lb__count">{at + 1} of {n}</span>
          {s.toml && <span class="lb__hint"><kbd>c</kbd> copy TOML</span>}
        </footer>
      </div>
    </dialog>
  );
}

/** A capture without the gallery's "(sim)" and "· simulated" tags. Each tag's cells go back to the border line or
 *  the padding after it, so every row keeps its width. */
export const untag = (html: string) => html
  .replace(/ \(sim\)([^<]*<\/span><span class="[^"]*">)─/g, "$1───────")
  .replace(/ · simulated/g, "            ");
/** A title without those tags. */
export const untitle = (title: string) => title.replace(/ \(sim\)| · simulated/g, "");

/**
 * Captures are grids, and a grid needs every glyph one cell wide. The braille, block and box-drawing glyphs
 * come from whatever font the viewer has, and some are wider or narrower than the cell. So measure each
 * glyph the captures use, once, and return a function that puts the ones that miss into a fixed cell.
 */
export async function cellFit(samples: string[]): Promise<(html: string) => string> {
  try { await Promise.all([document.fonts.load('400 13px "JetBrains Mono"'), document.fonts.ready]); } catch { /* measure what there is */ }
  const seen = new Set<string>();
  for (const h of samples) for (const c of h.replace(/<[^>]+>/g, "")) if (c > "~") seen.add(c);
  const probe = document.createElement("span");
  probe.style.cssText = "position:absolute;visibility:hidden;white-space:pre;font:100px var(--mono)";
  document.body.append(probe);
  const width = (c: string) => { probe.textContent = c.repeat(10); return probe.getBoundingClientRect().width; };
  const cell = width("0");
  const off = [...seen].filter((c) => Math.abs(width(c) - cell) > 1);
  probe.remove();
  if (!off.length) return (h) => h;
  const re = new RegExp(`[${off.join("").replace(/[\\\]^-]/g, "\\$&")}]`, "gu");
  return (h) => h.replace(re, "<i>$&</i>");
}
