//! Background map tiles fetched for the panel: one at a time, off the drawing's thread (a thread on the desktop,
//! the browser's fetch on the web), so the panel can show how far it is and the drawing stays usable. The engine
//! never goes online; it gets the tiles' bytes from here (BACKGROUNDMAP `tiles`).

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

/// The largest tile taken (a tile is some tens of kilobytes).
const MAX_TILE_BYTES: u64 = 4 << 20;

#[derive(Debug, Default)]
pub struct Job {
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    /// The first failure, to say why when none came.
    pub why: Option<String>,
    pub tiles: Vec<Value>,
    pub finished: bool,
    pub cancelled: bool,
}

pub type Shared = Arc<Mutex<Job>>;

pub fn lock(j: &Shared) -> std::sync::MutexGuard<'_, Job> {
    j.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A tile to fetch: z, x, y and its address.
pub struct Want {
    pub z: u64,
    pub x: u64,
    pub y: u64,
    pub url: String,
}

/// Start fetching; the job fills as tiles come, and `ctx` is asked to repaint after each.
pub fn start(want: Vec<Want>, ctx: egui::Context) -> Shared {
    let job: Shared = Arc::new(Mutex::new(Job { total: want.len(), ..Job::default() }));
    run(job.clone(), want, ctx);
    job
}

fn record(job: &Shared, w: &Want, got: Result<Vec<u8>, String>, ctx: &egui::Context) -> bool {
    let mut j = lock(job);
    j.done += 1;
    match got {
        Ok(bytes) => j.tiles.push(json!({ "z": w.z, "x": w.x, "y": w.y, "data": cadcraft_engine::cmd::file::base64_encode(&bytes) })),
        Err(e) => {
            j.failed += 1;
            j.why.get_or_insert(e);
        }
    }
    ctx.request_repaint();
    !j.cancelled
}

fn finish(job: &Shared, ctx: &egui::Context) {
    lock(job).finished = true;
    ctx.request_repaint();
}

#[cfg(not(target_arch = "wasm32"))]
fn run(job: Shared, want: Vec<Want>, ctx: egui::Context) {
    std::thread::spawn(move || {
        // A panic (a TLS set-up the build can't do) ends the job with a reason, not a panel waiting for ever.
        let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch_all(&job, &want, &ctx)));
        if let Err(p) = worked {
            let why = p.downcast_ref::<&str>().map(ToString::to_string).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "the fetch failed".into());
            let mut j = lock(&job);
            j.failed = j.total - j.tiles.len();
            j.why.get_or_insert(why);
        }
        finish(&job, &ctx);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_all(job: &Shared, want: &[Want], ctx: &egui::Context) {
    {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // The system's certificates, as craft-update's own requests (only those are built in).
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            // Tile services ask that a program says what it is.
            .user_agent(concat!("CADStudio/", env!("CARGO_PKG_VERSION"), " (survey tools background map)"))
            .build()
            .into();
        for w in want {
            let got = agent
                .get(&w.url)
                .call()
                .map_err(|e| e.to_string())
                .and_then(|mut r| r.body_mut().with_config().limit(MAX_TILE_BYTES).read_to_vec().map_err(|e| e.to_string()));
            if !record(job, w, got, ctx) {
                break;
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn run(job: Shared, want: Vec<Want>, ctx: egui::Context) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    async fn one(url: &str) -> Result<Vec<u8>, String> {
        let window = web_sys::window().ok_or("no window")?;
        let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(url)).await.map_err(|e| format!("{e:?}"))?.dyn_into().map_err(|_| "not a response")?;
        if !resp.ok() {
            return Err(format!("HTTP {}", resp.status()));
        }
        let buf = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?).await.map_err(|e| format!("{e:?}"))?;
        let bytes = js_sys::Uint8Array::new(&buf);
        if u64::from(bytes.length()) > MAX_TILE_BYTES {
            return Err("the tile is too large".into());
        }
        Ok(bytes.to_vec())
    }
    wasm_bindgen_futures::spawn_local(async move {
        for w in &want {
            let got = one(&w.url).await;
            if !record(&job, w, got, &ctx) {
                break;
            }
        }
        finish(&job, &ctx);
    });
}
