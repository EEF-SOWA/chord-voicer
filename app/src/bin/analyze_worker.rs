//! Web Worker for the web build: runs song analysis off the UI thread. It gets audio bytes and posts back
//! [worker_meta JSON, Float32Array of the decoded samples].
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
#[path = "../song.rs"]
mod song;

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::{JsCast, closure::Closure};
    let scope: web_sys::DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let reply = scope.clone();
    let on_message =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            let bytes = js_sys::Uint8Array::new(&e.data()).to_vec();
            let (meta, samples) = song::worker_meta(song::analyze(&bytes, None));
            let samples = js_sys::Float32Array::from(samples.as_slice());
            let msg = js_sys::Array::of2(&meta.into(), &samples);
            if let Err(err) =
                reply.post_message_with_transfer(&msg, &js_sys::Array::of1(&samples.buffer()))
            {
                web_sys::console::error_1(&err);
            }
        });
    scope.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}
