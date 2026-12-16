//! Browser file I/O: downloads through a Blob link, opens through a hidden file input.
//! The picker is async, so picked bytes land in PICKED and the app polls take_picked().
use std::cell::RefCell;
use wasm_bindgen::{JsCast, closure::Closure};

/// A fetch result: "chords", "saved", "audio" or "posted", and the body or an error.
type Fetched = (&'static str, Result<Vec<u8>, String>);

thread_local! {
    static PICKED: RefCell<Option<(String, Vec<u8>)>> = const { RefCell::new(None) };
    static FETCHED: RefCell<Vec<Fetched>> = const { RefCell::new(Vec::new()) };
    static ANALYZED: RefCell<Option<(String, Vec<f32>)>> = const { RefCell::new(None) };
}

pub fn save(name: &str, _label: &str, ext: &str, bytes: &[u8]) {
    let mime = if ext == "json" {
        "application/json"
    } else {
        "audio/midi"
    };
    if let Err(err) = download(name, mime, bytes) {
        web_sys::console::error_1(&err);
    }
}

fn download(name: &str, mime: &str, bytes: &[u8]) -> Result<(), wasm_bindgen::JsValue> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let a: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    // Revoking right away can cancel the download before the browser reads the blob.
    let revoke = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    web_sys::window()
        .ok_or("no window")?
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000)?;
    Ok(())
}

/// Starts the picker and returns None; the result arrives later through take_picked().
pub fn open(label: &str, exts: &[&str]) -> Option<Vec<u8>> {
    if let Err(err) = pick(label.to_string(), exts) {
        web_sys::console::error_1(&err);
    }
    None
}

fn pick(label: String, exts: &[&str]) -> Result<(), wasm_bindgen::JsValue> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let input: web_sys::HtmlInputElement = document.create_element("input")?.dyn_into()?;
    input.set_type("file");
    input.set_accept(
        &exts
            .iter()
            .map(|e| format!(".{e}"))
            .collect::<Vec<_>>()
            .join(","),
    );
    let picker = input.clone();
    let on_change = Closure::once(move || {
        let Some(file) = picker.files().and_then(|f| f.get(0)) else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(buf) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                PICKED.with(|p| *p.borrow_mut() = Some((label, bytes)));
            }
        });
    });
    input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();
    input.click();
    Ok(())
}

pub fn take_picked() -> Option<(String, Vec<u8>)> {
    PICKED.with(|p| p.borrow_mut().take())
}

/// Song id from a ?song=<id> page URL, as eefsowa.xyz opens the editor.
pub fn song_param() -> Option<u32> {
    let search = web_sys::window()?.location().search().ok()?;
    search
        .trim_start_matches('?')
        .split('&')
        .find_map(|kv| kv.strip_prefix("song="))?
        .parse()
        .ok()
}

/// Fetches the song's chords, its saved edit (empty when none), then its original audio; results land in take_fetched().
pub fn fetch_song(id: u32) {
    wasm_bindgen_futures::spawn_local(async move {
        for (label, url) in [
            ("chords", format!("/api/songs/{id}/chords.json")),
            ("saved", format!("/api/songs/{id}/voicer.json")),
            ("audio", format!("/audio/{id}/orig")),
        ] {
            let got = match get(&url, None).await {
                // Only a 404 means "no saved edit"; other failures must not let Save overwrite one.
                Err(e) if label == "saved" && e.as_string().as_deref() == Some("HTTP 404") => {
                    Ok(Vec::new())
                }
                got => got.map_err(|e| format!("{url}: {e:?}")),
            };
            let failed = got.is_err();
            FETCHED.with(|f| f.borrow_mut().push((label, got)));
            if failed {
                break;
            }
        }
    });
}

/// Saves the edit as the song's voicer.json; the result lands in take_fetched() as "posted".
pub fn post_song(id: u32, body: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let url = format!("/api/songs/{id}/voicer.json");
        let got = get(&url, Some(body))
            .await
            .map_err(|e| format!("{url}: {e:?}"));
        FETCHED.with(|f| f.borrow_mut().push(("posted", got)));
    });
}

/// GET, or POST with a JSON body.
async fn get(url: &str, body: Option<String>) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();
    if let Some(body) = body {
        init.set_method("POST");
        init.set_body(&body.into());
    }
    let resp: web_sys::Response =
        wasm_bindgen_futures::JsFuture::from(window.fetch_with_str_and_init(url, &init))
            .await?
            .dyn_into()?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()).into());
    }
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

pub fn take_fetched() -> Vec<Fetched> {
    FETCHED.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

/// Analyzes audio bytes in analyze-worker.js, next to the page; the result lands in take_analyzed().
/// If the worker fails (its script or wasm did not load), the analysis reruns on the UI thread.
/// Trunk's worker script does not start its wasm, so a small loader does, holding messages until it runs.
// shortcut: the worker files carry no content hash, so a 10 min cache can pair a new page with an old worker after a deploy; add ?v= when worker_meta changes.
pub fn analyze_in_worker(bytes: &[u8]) -> Result<(), wasm_bindgen::JsValue> {
    let href = web_sys::window().ok_or("no window")?.location().href()?;
    let base = web_sys::Url::new_with_base("./analyze-worker", &href)?.href();
    let loader = format!(
        "importScripts('{base}.js'); const held = []; onmessage = e => held.push(e); \
         wasm_bindgen('{base}_bg.wasm').then(() => held.forEach(e => onmessage(e)));"
    );
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("text/javascript");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(
        &js_sys::Array::of1(&loader.into()),
        &opts,
    )?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let worker = web_sys::Worker::new(&url)?;
    let done = worker.clone();
    let done_url = url.clone();
    let on_message = Closure::once_into_js(move |e: web_sys::MessageEvent| {
        let msg: js_sys::Array = e.data().unchecked_into();
        let meta = msg.get(0).as_string().unwrap_or_default();
        let samples = js_sys::Float32Array::new(&msg.get(1)).to_vec();
        ANALYZED.with(|a| *a.borrow_mut() = Some((meta, samples)));
        done.terminate();
        let _ = web_sys::Url::revoke_object_url(&done_url);
    });
    worker.set_onmessage(Some(on_message.unchecked_ref()));
    let failed = worker.clone();
    let retry = bytes.to_vec();
    let on_error = Closure::once_into_js(move || {
        let result = crate::song::worker_meta(crate::song::analyze(&retry, None));
        ANALYZED.with(|a| *a.borrow_mut() = Some(result));
        failed.terminate();
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    worker.set_onerror(Some(on_error.unchecked_ref()));
    worker.post_message(&js_sys::Uint8Array::from(bytes))
}

pub fn take_analyzed() -> Option<(String, Vec<f32>)> {
    ANALYZED.with(|a| a.borrow_mut().take())
}
