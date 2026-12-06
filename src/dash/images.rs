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

static CACHE: LazyLock<Mutex<HashMap<String, Loaded>>> = LazyLock::new(Default::default);

const MAX_BYTES: usize = 20 << 20;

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

pub fn get(key: &str) -> Option<Loaded> {
    CACHE.lock().ok()?.get(key).cloned()
}

/// Start loading `key` (from `resolve`), once, in the background.
pub fn want(key: &str) {
    let Ok(mut cache) = CACHE.lock() else { return };
    if cache.contains_key(key) {
        return;
    }
    cache.insert(key.to_string(), Loaded::Loading);
    drop(cache);
    let key = key.to_string();
    std::thread::spawn(move || {
        let loaded = load(&key);
        if let Ok(mut cache) = CACHE.lock() {
            cache.insert(key, loaded);
        }
    });
}

/// Wait until no picture is loading, or `limit` passes: `--print` draws once.
pub fn settle(limit: Duration) {
    let end = std::time::Instant::now() + limit;
    let loading = || CACHE.lock().is_ok_and(|c| c.values().any(|l| matches!(l, Loaded::Loading)));
    while loading() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Load `key` now and keep it: for `data:` URIs, which read no file and no
/// network, and for tests.
pub fn load_now(key: &str) -> Loaded {
    let loaded = load(key);
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(key.to_string(), loaded.clone());
    }
    loaded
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

/// Start loading the picture of every image panel that has data.
pub fn prefetch(d: &Dash) {
    for ps in &d.panels {
        if let Ok(PanelData::Image { src, .. }) = &ps.data {
            want(&resolve(&d.dash.dir, src));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x2 PNG: red, green, blue, white.
    pub const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC";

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
        assert!(matches!(load_now(&key), Loaded::Ready(_)));
        assert!(matches!(get(&key), Some(Loaded::Ready(_))));
        assert!(matches!(load(&resolve(&dir, "missing.png")), Loaded::Failed(_)));
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        assert!(matches!(load(&resolve(&dir, "notes.txt")), Loaded::Failed(e) if e.contains("not a picture")));
        assert!(matches!(load("data:image/png,raw"), Loaded::Failed(e) if e.contains("base64")));
        assert_eq!(resolve(&dir, "https://x/y.png"), "https://x/y.png");
        std::fs::remove_dir_all(dir).ok();
    }
}
