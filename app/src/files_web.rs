//! Browser file I/O: downloads through a Blob link, opens through a hidden file input.
//! The picker is async, so picked bytes land in PICKED and the app polls take_picked().
use std::cell::RefCell;
use wasm_bindgen::{JsCast, closure::Closure};

thread_local! {
    static PICKED: RefCell<Option<(String, Vec<u8>)>> = const { RefCell::new(None) };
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
