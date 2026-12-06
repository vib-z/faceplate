//! Pictures for image panels: read from a file, a `data:` URI or an http(s)
//! URL on a background thread, decoded once and kept in memory. Drawing only
//! reads this cache; it never fetches.

use base64::Engine;
use image::DynamicImage;
use ratatui_image::picker::Picker;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use super::model::PanelData;
use super::ui::Dash;

#[derive(Clone)]
pub enum Loaded {
    Loading,
    Ready(Arc<DynamicImage>),
    Failed(String),
}

/// A picture as last loaded: its generation (new on every load, so a
/// drawn picture knows when to redraw), and for a file the size and time it
/// had then, so an unchanged file is not read again.
struct Entry {
    loaded: Loaded,
    generation: u64,
    stamp: Option<(u64, std::time::SystemTime)>,
    at: std::time::Instant,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<String, Entry>,
    /// Keys being loaded now: a second request waits for the first.
    inflight: std::collections::HashSet<String>,
    generation: u64,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

const MAX_BYTES: usize = 20 << 20;
/// How soon a picture that failed is tried again without a refresh.
const RETRY: Duration = Duration::from_secs(10);
/// How old a picture from a URL gets before a live fetch reads it again.
const MAX_AGE: Duration = Duration::from_secs(30);

/// The cache key for a source: URIs and URLs as they are, a path from the
/// spec's folder (or home, for `~/`).
pub fn resolve(dir: &Path, src: &str) -> String {
    if src.starts_with("data:") || src.starts_with("http://") || src.starts_with("https://") {
        return src.to_string();
    }
    let path = match src.strip_prefix("~/") {
        Some(rest) => Path::new(&std::env::var("HOME").unwrap_or_default()).join(rest),
        None => dir.join(src),
    };
    path.to_string_lossy().into_owned()
}

/// The picture as last loaded, and its generation.
pub fn get(key: &str) -> Option<(Loaded, u64)> {
    let cache = CACHE.lock().ok()?;
    cache.entries.get(key).map(|e| (e.loaded.clone(), e.generation))
}

fn is_url(key: &str) -> bool {
    key.starts_with("http://") || key.starts_with("https://")
}

fn stamp(key: &str) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(key).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Load `key` (from `resolve`) in the background when it is new or has
/// gone stale: a file that changed or appeared, a URL that failed a while
/// ago or loaded long ago. With `force` (a refresh) a file or URL is read
/// again even when nothing says it changed. A `data:` URI never changes.
fn start(key: &str, force: bool) {
    let Ok(mut cache) = CACHE.lock() else { return };
    if cache.inflight.contains(key) {
        return;
    }
    match cache.entries.get(key) {
        Some(_) if key.starts_with("data:") => return,
        Some(e) if is_url(key) && !force && e.at.elapsed() < if matches!(e.loaded, Loaded::Failed(_)) { RETRY } else { MAX_AGE } => {
            return;
        }
        Some(e) if !is_url(key) && !force && e.stamp == stamp(key) => return,
        Some(_) => {}
        None => {
            let at = std::time::Instant::now();
            cache.entries.insert(key.to_string(), Entry { loaded: Loaded::Loading, generation: 0, stamp: None, at });
        }
    }
    cache.inflight.insert(key.to_string());
    drop(cache);
    let key = key.to_string();
    std::thread::spawn(move || {
        let before = stamp(&key);
        let loaded = load(&key);
        keep(&key, loaded, before);
    });
}

/// Store a load's result under a new generation; the picture shown so far
/// stays until then.
fn keep(key: &str, loaded: Loaded, stamp: Option<(u64, std::time::SystemTime)>) -> u64 {
    let Ok(mut cache) = CACHE.lock() else { return 0 };
    cache.generation += 1;
    let generation = cache.generation;
    let at = std::time::Instant::now();
    cache.entries.insert(key.to_string(), Entry { loaded, generation, stamp, at });
    cache.inflight.remove(key);
    generation
}

/// Wait until no picture is loading, or `limit` passes: `--print` draws once.
pub fn settle(limit: Duration) {
    let end = std::time::Instant::now() + limit;
    let loading = || CACHE.lock().is_ok_and(|c| !c.inflight.is_empty());
    while loading() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn load(key: &str) -> Loaded {
    match bytes(key).and_then(|b| {
        image::load_from_memory(&b).map_err(|e| format!("not a picture: {e}"))
    }) {
        Ok(img) => Loaded::Ready(Arc::new(img)),
        Err(e) => Loaded::Failed(e),
    }
}

fn bytes(key: &str) -> Result<Vec<u8>, String> {
    let out = if let Some(rest) = key.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',').ok_or("a data: URI needs a comma")?;
        if !meta.ends_with(";base64") {
            return Err("only base64 data: URIs".into());
        }
        base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|e| format!("bad base64: {e}"))?
    } else if key.starts_with("http://") || key.starts_with("https://") {
        fetch(key)?
    } else {
        let len = std::fs::metadata(key).map_err(|e| e.to_string())?.len();
        if len > MAX_BYTES as u64 {
            return Err("over 20 MB".into());
        }
        std::fs::read(key).map_err(|e| e.to_string())?
    };
    if out.len() > MAX_BYTES {
        return Err("over 20 MB".into());
    }
    Ok(out)
}

/// GET a URL: no cookies, 15 s, at most 20 MB.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let mut resp = client.get(url).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        let mut out = vec![];
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            out.extend_from_slice(&chunk);
            if out.len() > MAX_BYTES {
                return Err("over 20 MB".into());
            }
        }
        Ok(out)
    })
}

/// The terminal's graphics protocol (Kitty, Sixel, iTerm2, else half
/// blocks), probed once. Call after the alternate screen is up and before
/// reading events: the probe writes a query and reads the answer.
pub fn probe() -> Picker {
    // A multiplexer answers for the outer terminal but may not pass images on.
    if std::env::var_os("TMUX").is_some() || std::env::var_os("ZELLIJ").is_some() {
        return Picker::halfblocks();
    }
    Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
}

/// Start loading the picture of every image panel that has data, when it
/// is new or stale; with `force` (a refresh), every file and URL again,
/// panels without a source too.
pub fn prefetch(d: &Dash, force: bool) {
    for ps in &d.panels {
        if let Ok(PanelData::Image { src, .. }) = &ps.data {
            start(&resolve(&d.dash.dir, src), force);
        }
    }
}

/// Try again each picture that failed a while ago. The event loop calls
/// this every turn, so a picture that failed comes back without a refresh.
pub fn retry(d: &Dash) {
    for ps in &d.panels {
        if let Ok(PanelData::Image { src, .. }) = &ps.data {
            let key = resolve(&d.dash.dir, src);
            let due = CACHE.lock().is_ok_and(|c| {
                c.entries.get(&key).is_some_and(|e| matches!(e.loaded, Loaded::Failed(_)) && e.at.elapsed() >= RETRY)
            });
            if due {
                start(&key, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x2 PNG: red, green, blue, white.
    pub const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC";
    /// A 1x1 black PNG.
    pub const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==";

    #[test]
    fn a_file_reloads_when_it_changes_and_a_failure_recovers() {
        let dir = std::env::temp_dir().join(format!("mcpv-img-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = resolve(&dir, "pic.png");
        start(&key, false);
        settle(Duration::from_secs(5));
        let Some((Loaded::Failed(_), g0)) = get(&key) else { panic!("a missing file fails") };
        // The file appears: the next refresh loads it.
        let png = |b64: &str| base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        std::fs::write(dir.join("pic.png"), png(PNG)).unwrap();
        start(&key, false);
        settle(Duration::from_secs(5));
        let Some((Loaded::Ready(img), g1)) = get(&key) else { panic!("it loads once it exists") };
        assert_eq!((img.width(), img.height(), g1 > g0), (2, 2, true));
        // Unchanged, it is not read again; changed in place, it is.
        start(&key, false);
        settle(Duration::from_secs(5));
        assert_eq!(get(&key).unwrap().1, g1);
        std::fs::write(dir.join("pic.png"), png(PNG_1X1)).unwrap();
        start(&key, false);
        settle(Duration::from_secs(5));
        let Some((Loaded::Ready(img), g2)) = get(&key) else { panic!() };
        assert_eq!((img.width(), g2 > g1), (1, true));
        // A forced refresh reads it even unchanged.
        start(&key, true);
        settle(Duration::from_secs(5));
        assert!(get(&key).unwrap().1 > g2);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Backdate `key`'s last load by `by`, as if that much time had passed.
    fn age(key: &str, by: Duration) {
        let mut cache = CACHE.lock().unwrap();
        let e = cache.entries.get_mut(key).unwrap();
        e.at = e.at.checked_sub(by).unwrap();
    }

    #[test]
    fn a_failed_url_retries_on_its_own_and_an_old_one_reloads_on_a_fetch() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        // A loopback stub: not found the first time, the picture after.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/pic.png", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let served = hits.clone();
        std::thread::spawn(move || {
            let png = base64::engine::general_purpose::STANDARD.decode(PNG).unwrap();
            for mut conn in listener.incoming().flatten() {
                let mut req = vec![];
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match conn.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let body: &[u8] = if served.fetch_add(1, Ordering::SeqCst) == 0 { b"" } else { &png };
                let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                conn.write_all(head.as_bytes()).ok();
                conn.write_all(body).ok();
            }
        });
        let spec = format!("title = \"t\"\n[[panel]]\ntitle = \"img\"\nkind = \"image\"\nsrc = \"{url}\"\n");
        let d = Dash::new(
            crate::dash::spec::Dashboard::parse(&spec).unwrap(),
            crate::theme::Palette::preset(crate::theme::Preset::Terminal),
            vec![],
        );
        let wait = || settle(Duration::from_secs(5));
        prefetch(&d, false);
        wait();
        assert!(matches!(get(&url), Some((Loaded::Failed(e), _)) if e.contains("404")));
        // The event loop's tick leaves a fresh failure alone, and tries again
        // once the backoff has passed: no refresh needed.
        retry(&d);
        wait();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        age(&url, RETRY);
        retry(&d);
        wait();
        assert!(matches!(get(&url), Some((Loaded::Ready(_), _))));
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        // A live fetch reads a ready URL again once it is old, not before.
        prefetch(&d, false);
        wait();
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        age(&url, MAX_AGE);
        prefetch(&d, false);
        wait();
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn loads_data_uris_and_files_and_refuses_the_rest() {
        let uri = format!("data:image/png;base64,{PNG}");
        let Loaded::Ready(img) = load(&uri) else {
            panic!("a base64 PNG decodes")
        };
        assert_eq!((img.width(), img.height()), (2, 2));
        let dir = std::env::temp_dir().join(format!("mcpv-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(PNG).unwrap();
        std::fs::write(dir.join("dot.png"), bytes).unwrap();
        let key = resolve(&dir, "dot.png");
        start(&key, false);
        settle(Duration::from_secs(5));
        assert!(matches!(get(&key), Some((Loaded::Ready(_), _))));
        assert!(matches!(load(&resolve(&dir, "missing.png")), Loaded::Failed(_)));
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        assert!(matches!(load(&resolve(&dir, "notes.txt")), Loaded::Failed(e) if e.contains("not a picture")));
        assert!(matches!(load("data:image/png,raw"), Loaded::Failed(e) if e.contains("base64")));
        assert_eq!(resolve(&dir, "https://x/y.png"), "https://x/y.png");
        std::fs::remove_dir_all(dir).ok();
    }
}
