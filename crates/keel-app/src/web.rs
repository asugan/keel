//! Browser glue: page URL options, reporting results to the page and
//! surfacing panics.

use wasm_bindgen::{JsCast, JsValue};

/// The page URL's query string, e.g. `?frames=60`.
pub(crate) fn query() -> String {
    web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default()
}

/// Hands `json`, with the screenshot PNG if any, to
/// `window.keelReport(json, png)` when the page defines that function, and
/// logs it to the console otherwise.
pub(crate) fn report(json: &str, png: Option<&[u8]>) {
    let hook = web_sys::window()
        .and_then(|window| js_sys::Reflect::get(&window, &JsValue::from_str("keelReport")).ok())
        .and_then(|hook| hook.dyn_into::<js_sys::Function>().ok());
    let Some(hook) = hook else {
        web_sys::console::log_1(&JsValue::from_str(json));
        return;
    };
    let png = png.map_or(JsValue::UNDEFINED, |png| {
        js_sys::Uint8Array::from(png).into()
    });
    if let Err(err) = hook.call2(&JsValue::NULL, &JsValue::from_str(json), &png) {
        web_sys::console::log_1(&JsValue::from_str(json));
        web_sys::console::error_2(&JsValue::from_str("keelReport failed:"), &err);
    }
}

/// Reports a run that failed before it could produce a report.
pub(crate) fn report_error(err: &keel_core::Diagnostic) {
    web_sys::console::error_1(&JsValue::from_str(&err.line()));
    report(&crate::report::error_json(err), None);
}

/// Sends panics to the console and the page's `keelReport`, so an automated
/// run fails at once instead of waiting for its timeout.
pub(crate) fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        report_error(&keel_core::Diagnostic::new(
            keel_core::Code::PANICKED,
            format!("panic: {info}"),
        ));
    }));
}

/// A URL query parameter, decoded.
pub(crate) fn query_param(name: &str) -> Option<String> {
    query()
        .trim_start_matches('?')
        .split('&')
        .filter_map(|pair| pair.split_once('=').or(Some((pair, ""))))
        .find(|(key, _)| crate::config::percent_decode(key).is_ok_and(|key| key == name))
        .and_then(|(_, value)| crate::config::percent_decode(value).ok())
}
