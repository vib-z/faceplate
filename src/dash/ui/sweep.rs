//! The hostile-data sweep: every gallery panel with its data turned hostile
//! one way at a time (as it is, wide and empty text, extreme numbers, numbers as
//! "NaN" or "inf" text, empty and one-item lists, 60-character titles and
//! number decorations), drawn zoomed at widths 1 to 200 and heights 1 to 50,
//! mid-update and at rest, scrolled halfway at every other size, then printed
//! at each width. Nothing may panic or hang. The cases known to fail are
//! listed in `known!` below and in
//! polish/SWEEP.md; each has its own ignored test until its owner fixes it.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::{Terminal, backend::TestBackend};
use serde_json::{Value, json};

use super::motion::Clock;
use super::motion::tests::{NOW, load};
use super::{Dash, Fetched};
use crate::dash::spec::Chrome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hostile {
    /// The gallery's own data: what fails here fails at a size, whatever the data.
    AsIs,
    WideText,
    EmptyText,
    Max,
    Min,
    Zero,
    NegZero,
    Tiny,
    NanText,
    InfText,
    NoItems,
    OneItem,
    LongDecor,
    /// Number strings whose exponent overflows i64 when it is shifted.
    ExpUnder,
    ExpOver,
    /// Number strings past f64's range: -0 and below its smallest subnormal.
    NegZeroPast,
    TinyPast,
    /// 2^53 + 1, the first integer a f64 cannot hold.
    PastExact,
    /// f64's smallest subnormal and its largest value.
    Subnormal,
    F64Max,
}

const ALL: [Hostile; 20] = [
    Hostile::AsIs,
    Hostile::WideText,
    Hostile::EmptyText,
    Hostile::Max,
    Hostile::Min,
    Hostile::Zero,
    Hostile::NegZero,
    Hostile::Tiny,
    Hostile::NanText,
    Hostile::InfText,
    Hostile::NoItems,
    Hostile::OneItem,
    Hostile::LongDecor,
    Hostile::ExpUnder,
    Hostile::ExpOver,
    Hostile::NegZeroPast,
    Hostile::TinyPast,
    Hostile::PastExact,
    Hostile::Subnormal,
    Hostile::F64Max,
];

const WIDTHS: [u16; 6] = [1, 2, 20, 40, 80, 200];
const HEIGHTS: [u16; 4] = [1, 3, 12, 50];
/// New data lands at frame 200: 200 and 202 are mid-update and mid-entrance,
/// 400 is at rest.
const FRAMES: [u64; 3] = [200, 202, 400];
/// One draw slower than this counts as a hang.
const SLOW: Duration = Duration::from_secs(3);

/// Every string, number or list in `v` turned the hostile way `h`.
fn turn(v: &Value, h: Hostile) -> Value {
    match v {
        // A number written as a string, as order books write prices, is a number.
        Value::String(t) if t.trim().parse::<f64>().is_ok() && !matches!(h, Hostile::WideText | Hostile::EmptyText) => turn(&json!(1), h),
        Value::String(_) => match h {
            Hostile::WideText => Value::String("漢".repeat(40)),
            Hostile::EmptyText => Value::String(String::new()),
            _ => v.clone(),
        },
        Value::Number(_) => match h {
            Hostile::Max => json!(1e308),
            Hostile::Min => json!(-1e308),
            Hostile::Zero => json!(0),
            Hostile::NegZero => json!(-0.0),
            Hostile::Tiny => json!(1e-308),
            Hostile::NanText => json!("NaN"),
            Hostile::InfText => json!("inf"),
            Hostile::ExpUnder => json!("0e-9223372036854775808"),
            Hostile::ExpOver => json!("1e9223372036854775807"),
            Hostile::NegZeroPast => json!("-0e400"),
            Hostile::TinyPast => json!("1e-400"),
            Hostile::PastExact => json!("9007199254740993"),
            Hostile::Subnormal => json!(5e-324),
            Hostile::F64Max => json!(f64::MAX),
            _ => v.clone(),
        },
        Value::Array(a) => match h {
            Hostile::NoItems => Value::Array(vec![]),
            Hostile::OneItem => Value::Array(a.iter().take(1).map(|x| turn(x, h)).collect()),
            _ => Value::Array(a.iter().map(|x| turn(x, h)).collect()),
        },
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), turn(x, h))).collect()),
        _ => v.clone(),
    }
}

/// One panel that failed one way, at one size or print width.
#[derive(Debug)]
struct Failure {
    title: String,
    hostile: Hostile,
    at: String,
    what: String,
}

thread_local! {
    /// Where the last panic on this sweep thread happened.
    static WHERE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Sweep threads keep their panics quiet and note where they happened;
/// every other thread's panic reads as before.
fn quiet_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current()
                .name()
                .is_some_and(|n| n.starts_with("sweep "))
            {
                let mut at = info
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                if !at.starts_with("src/") {
                    // Inside std or a crate: name the first of our functions.
                    let trace = std::backtrace::Backtrace::force_capture().to_string();
                    let ours = trace
                        .lines()
                        .map(str::trim)
                        .find(|l| l.contains("dash::") && !l.contains("sweep"));
                    if let Some(f) = ours {
                        at = format!("{at} in {}", f.split_once(": ").map_or(f, |x| x.1));
                    }
                }
                WHERE.with(|w| *w.borrow_mut() = Some(at));
            } else {
                before(info);
            }
        }));
    });
}

/// Runs `draw`; a panic or a draw slower than `SLOW` comes back as words.
fn guarded(draw: impl FnOnce()) -> Option<String> {
    let start = Instant::now();
    match catch_unwind(AssertUnwindSafe(draw)) {
        Err(e) => {
            let msg = e
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| e.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let at = WHERE.with(|w| w.borrow_mut().take()).unwrap_or_default();
            let first = msg
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>();
            Some(format!("panic at {at}: {first}"))
        }
        Ok(()) if start.elapsed() > SLOW => {
            Some(format!("took {:.1}s", start.elapsed().as_secs_f64()))
        }
        Ok(()) => None,
    }
}

fn shot(d: &Dash, frame: u64, w: u16, h: u16) {
    d.clock.set(Clock {
        pinned: Some(frame),
        now: Some(NOW),
        ..d.clock.get()
    });
    let mut t = Terminal::new(TestBackend::new(w, h)).expect("backend");
    t.draw(|f| d.draw(f)).expect("draw");
}

/// The gallery with its data turned `h` at frame 200. Panels named in `off`
/// (known failures) show an error instead of drawing.
fn hostile_board(h: Hostile, off: &[&str]) -> (Dash, Vec<String>) {
    let mut d = load("gallery/gallery.toml", 100, &[]);
    let titles: Vec<String> = d.dash.panels.iter().map(|p| p.title.clone()).collect();
    if h == Hostile::LongDecor {
        let long = "USD ".repeat(15);
        for p in &mut d.dash.panels {
            p.title = format!("{long}{}", p.title);
            p.fmt.prefix = Some(long.clone());
            p.fmt.suffix = Some(long.clone());
        }
    }
    // A known failure may panic as its data is read, not only as it draws:
    // it reads none.
    for (p, t) in d.dash.panels.iter_mut().zip(&titles) {
        if off.contains(&t.as_str()) {
            p.source = None;
        }
    }
    d.clock.set(Clock {
        pinned: Some(200),
        now: Some(NOW),
        ..d.clock.get()
    });
    for s in 0..d.sources.len() {
        if let Some(now) = d.sources[s].now.clone() {
            d.set_fetched(
                s,
                Fetched {
                    at: now.at,
                    result: turn(&now.result, h),
                },
            );
        }
    }
    d.enter();
    for (k, t) in titles.iter().enumerate() {
        if off.contains(&t.as_str()) {
            d.panels[k].data = Err("a known failure, skipped by the sweep".into());
        }
    }
    (d, titles)
}

/// Draws each panel zoomed at every size, as on screen and as print lays it
/// out, then prints the board at every
/// width. A panic leaves the board as it was mid-draw, so
/// the board is made again after one.
fn sweep(h: Hostile, only: Option<&str>, off: &[&str], tx: &mpsc::Sender<Word>) -> Vec<Failure> {
    let mut fails = vec![];
    let (mut d, titles) = hostile_board(h, off);
    for (p, title) in titles.iter().enumerate() {
        if off.contains(&title.as_str()) || only.is_some_and(|o| o != title) {
            continue;
        }
        // Print lays some kinds out differently (a row per flow, say), so
        // every size is drawn both ways.
        for print in [false, true] {
            let how = if print { " print" } else { "" };
            for (w, ht, frame) in every_size(p) {
                let _ = tx.send(Word::Starts(format!(
                    "{h:?} {title} {w}x{ht} frame {frame}{how}"
                )));
                d.focus = p;
                d.set_zoom(true);
                d.print = print;
                // Every other size scrolled halfway, as the wheel leaves it.
                d.panels[p].offset = if (w + ht) % 2 == 1 { d.len(p) / 2 } else { 0 };
                if let Some(what) = guarded(|| shot(&d, frame, w, ht)) {
                    fails.push(Failure {
                        title: title.clone(),
                        hostile: h,
                        at: format!("{w}x{ht} frame {frame}{how}"),
                        what,
                    });
                    d = hostile_board(h, off).0;
                }
            }
        }
    }
    d.set_zoom(false);
    d.print = false;
    // Each width as printed, and at rest with minimal chrome.
    for (w, chrome) in WIDTHS.into_iter().flat_map(|w| [(w, Chrome::Always), (w, Chrome::Minimal)]) {
        let _ = tx.send(Word::Starts(format!("{h:?} print {w} chrome {chrome:?}")));
        d.dash.chrome = chrome;
        if let Some(what) = guarded(|| {
            let _ = crate::dash::print(&d, w);
        }) {
            let title = only.unwrap_or("(the whole board)").to_string();
            fails.push(Failure {
                title,
                hostile: h,
                at: format!("--print width {w} chrome {chrome:?}"),
                what,
            });
            d = hostile_board(h, off).0;
            d.hold_still();
        }
    }
    fails
}

/// Every size, at a frame that turns with the panel.
fn every_size(p: usize) -> Vec<(u16, u16, u64)> {
    let mut out = vec![];
    for (k, w) in WIDTHS.iter().enumerate() {
        for (j, ht) in HEIGHTS.iter().enumerate() {
            out.push((*w, *ht, FRAMES[(p + k + j) % FRAMES.len()]));
        }
    }
    out
}

/// What a sweep thread says: the case it starts, then its failures.
enum Word {
    Starts(String),
    Done(Vec<Failure>),
}

/// Runs the sweeps, each on its own thread. Thirty seconds with no word from any
/// of them is a hang.
fn run(cases: Vec<(Hostile, Option<&'static str>)>) -> Vec<Failure> {
    quiet_panics();
    let (tx, rx) = mpsc::channel::<Word>();
    let n = cases.len();
    for (h, only) in cases {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name(format!("sweep {h:?}"))
            .spawn(move || {
                crate::views::FROZEN_NOW.with(|c| c.set(Some(NOW)));
                let off: Vec<&str> = KNOWN
                    .iter()
                    .filter(|k| (k.1 == h || k.1 == Hostile::AsIs) && Some(k.0) != only)
                    .map(|k| k.0)
                    .collect();
                let fails = sweep(h, only, &off, &tx);
                let _ = tx.send(Word::Done(fails));
            })
            .expect("thread");
    }
    drop(tx);
    let (mut fails, mut finished) = (vec![], 0);
    let mut last = std::collections::BTreeMap::new();
    while finished < n {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Word::Starts(case)) => {
                last.insert(case.split(' ').next().unwrap_or("").to_string(), case);
            }
            Ok(Word::Done(f)) => {
                fails.extend(f);
                finished += 1;
            }
            Err(e) => panic!(
                "{}; the last case each sweep started: {:?}",
                match e {
                    mpsc::RecvTimeoutError::Timeout => "a sweep hung",
                    mpsc::RecvTimeoutError::Disconnected => "a sweep panicked outside a draw, as it read its data",
                },
                last.values().collect::<Vec<_>>()
            ),
        }
    }
    fails
}

fn report(fails: &[Failure]) -> String {
    let mut s = format!("{} failures:\n", fails.len());
    for f in fails {
        s += &format!("- {:?} · {} · {} · {}\n", f.hostile, f.title, f.at, f.what);
    }
    s
}

/// The sweep's board is the gallery, so it meets every kind, a2ui too.
#[test]
fn the_sweep_meets_the_a2ui_kind() {
    let (d, titles) = hostile_board(Hostile::WideText, &[]);
    let k = d.dash.panels.iter().position(|p| p.kind == crate::dash::spec::Kind::A2ui).expect("an a2ui panel in the sweep");
    assert!(titles[k].starts_with("a2ui"), "{}", titles[k]);
}

#[test]
fn hostile_data_never_panics_or_hangs() {
    let fails = run(ALL.iter().map(|h| (*h, None)).collect());
    assert!(fails.is_empty(), "{}", report(&fails));
}

#[test]
fn values_too_far_apart_to_chart_are_said_in_words() {
    // ratatui's canvas overflows placing a point on a span near f64's limit
    // and walks a line out to usize::MAX: the draw never ends. The sweep's
    // inputs turn every number the same; these mix the ends of the line.
    use crate::dash::ui::motion2::kit::{board, feed, shot};
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut one = board("kind = \"line\"\nvalue = \"r[].v\"\nlabel = \"r[].k\"");
        feed(&mut one, 0, json!({"r": [{"k": "a", "v": 0}, {"k": "b", "v": 1e308}]}));
        let mut two = board("kind = \"line\"\nlabel = \"r[].k\"\nseries = [\"r[].v\", \"r[].w\"]");
        feed(&mut two, 0, json!({"r": [{"k": "a", "v": 0, "w": 1}, {"k": "b", "v": 1e308, "w": 2}]}));
        let _ = tx.send((shot(&one, 400, 40, 12), shot(&two, 400, 40, 12)));
    });
    let (one, two) = rx.recv_timeout(Duration::from_secs(10)).expect("the line hung");
    let dots = |s: &str| s.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c));
    assert!(one.contains("1.0e308") && !dots(&one), "one series: its last value in words, no chart\n{one}");
    assert!(two.contains("1.0e308") && !dots(&two), "two series: each last value in words, no chart\n{two}");
}

#[test]
fn bars_at_the_ends_of_the_number_line_stay_full_and_say_their_values() {
    // grouped floored its axis at f64::EPSILON, so values of 1e-308 drew
    // empty bars beside "1.0e-308"; every bar equal to the largest is full.
    use crate::dash::ui::motion2::kit::{board, feed, shot};
    let spec = "kind = \"grouped\"\ngroup_by = \"r[].d\"\nsplit_by = \"r[].p\"\nvalue = \"r[].n\"";
    for n in [1e-308, 1e308] {
        let mut d = board(spec);
        let rows: Vec<Value> = ["Mon", "Tue"].iter().flat_map(|day| ["a", "b"].map(|p| json!({"d": day, "p": p, "n": n}))).collect();
        feed(&mut d, 0, json!({ "r": rows }));
        let s = shot(&d, 400, 40, 12);
        let full: Vec<&str> = s.lines().filter(|l| l.contains("████")).collect();
        assert_eq!(full.len(), 4, "four full bars at {n:e}\n{s}");
        assert!(full.iter().all(|l| l.contains(&format!("{n:.1e}"))), "each says its value\n{s}");
    }
}

#[test]
fn a_gauge_says_its_share_past_the_bar_and_draws_none_without_one() {
    use crate::dash::ui::motion2::kit::{board, feed, shot};
    let gauge = |v: Value, m: Value| {
        let mut d = board("kind = \"gauge\"\nvalue = \"v\"\nmax = \"m\"");
        feed(&mut d, 0, json!({"v": v, "m": m}));
        shot(&d, 400, 30, 7)
    };
    let over = gauge(json!(120), json!(100));
    let bar = over.lines().find(|l| l.contains('━')).unwrap_or_default();
    assert!(over.contains("120%") && !bar.contains('─'), "a full bar, the true share\n{over}");
    let none = gauge(json!("inf"), json!("inf"));
    assert!(none.contains("inf of inf") && none.contains('—') && !none.contains('━') && !none.contains("%"), "no share: no bar, no percent\n{none}");
}

#[test]
fn a_level_too_narrow_for_its_decoration_still_says_its_number() {
    use crate::dash::ui::motion2::kit::{board, feed, shot};
    let long = "USD ".repeat(15);
    let mut d = board(&format!("kind = \"level\"\nvalue = \"s[]\"\nprefix = \"{long}\"\nsuffix = \" per second\""));
    feed(&mut d, 0, json!({"s": [120, 131, 142]}));
    let s = shot(&d, 400, 40, 8);
    assert!(s.lines().any(|l| l.contains("██  142│")), "the number alone, at the right\n{s}");
    let mut d = board("kind = \"level\"\nvalue = \"s[]\"\nsuffix = \" per second\"");
    feed(&mut d, 0, json!({"s": [120, 131, 142]}));
    assert!(shot(&d, 400, 40, 8).contains("142 per second"), "a label that fits keeps its suffix");
}

#[test]
fn equal_parts_at_either_end_of_f64_get_equal_tiles_and_true_shares() {
    // squarify scaled by w * h / total: at 1e-308 that overflowed and the
    // tile edges with it; at 1e308 the total did, and each share read 0%.
    use crate::dash::ui::motion2::kit::{board, feed, shot};
    for (n, share) in [(1e-308, None), (1e308, Some("—")), (5.0, Some("33%"))] {
        let mut d = board("kind = \"treemap\"\nvalue = \"r[].v\"\nlabel = \"r[].k\"");
        feed(&mut d, 0, json!({"r": [{"k": "alpha", "v": n}, {"k": "beta", "v": n}, {"k": "gamma", "v": n}]}));
        let s = shot(&d, 400, 40, 12);
        let top = s.lines().find(|l| l.contains("╭alpha")).unwrap_or_else(|| panic!("tiles\n{s}"));
        assert!(top.contains("──╮╭beta") && top.contains("──╮╭gamma"), "three tiles side by side\n{s}");
        assert!(share.is_none_or(|p| s.matches(&format!(" {p}╯")).count() == 3), "each tile's share reads {share:?}\n{s}");
    }
}

/// Known failures, by gallery title and hostile input: the sweep skips
/// each, and each has an ignored test of its own that its owner turns on
/// once it passes.
macro_rules! known {
    ($($name:ident: $title:literal, $h:ident;)*) => {
        const KNOWN: &[(&str, Hostile)] = &[$(($title, Hostile::$h)),*];
        $(
            #[test]
            #[ignore = "a known failure: see polish/SWEEP.md"]
            fn $name() {
                let fails = run(vec![(Hostile::$h, Some($title))]);
                assert!(fails.is_empty(), "{}", report(&fails));
            }
        )*
    };
}

known! {}
