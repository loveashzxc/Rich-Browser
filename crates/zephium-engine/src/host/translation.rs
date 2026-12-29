//! Only the top frame of a presented browser tab in the caller's own native
//! window. No debugging port, binding, page-world script or arbitrary CDP API.
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2,
};
use windows::core::HSTRING;
use wry::WebViewExtWindows;
use zephium_core::ids::{ItemId, WindowId};

fn call(
    core: &ICoreWebView2,
    method: &'static str,
    parameters: Value,
    done: impl FnOnce(Value) + 'static,
) {
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, reply| {
            if status.is_ok() {
                if let Ok(result) = serde_json::from_str(&reply) {
                    done(result);
                }
            }
            Ok(())
        }));
    // SAFETY: all callbacks and the live controller stay on the WebView STA.
    unsafe {
        let _ = core.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(parameters.to_string()),
            &handler,
        );
    }
}

/// Supplied strings are data arguments, never part of the function source.
/// If a tab goes away or changes owner the reply channel is dropped.
pub fn translation_step(
    window: WindowId,
    id: ItemId,
    input: Value,
    done: impl FnOnce(Value) + 'static,
) {
    super::try_with(move |host| {
        let Some(view) = host.views.get(&id) else {
            return;
        };
        if !view.presentable
            || !view.presentation_permit.load(Ordering::Acquire)
            || !view.download_surface_intent.load(Ordering::Acquire)
            || host.window_holding(view) != Some(window)
        {
            return;
        }
        let core = view.webview();
        call(&core.clone(), "Page.getFrameTree", json!({}), move |tree| {
            let frame = &tree["frameTree"]["frame"];
            if !frame["url"]
                .as_str()
                .is_some_and(|url| url.starts_with("https://") || url.starts_with("http://"))
            {
                return;
            }
            let Some(frame) = frame["id"].as_str() else {
                return;
            };
            call(
                &core.clone(),
                "Page.createIsolatedWorld",
                json!({"frameId":frame,"worldName":"Rich.LocalTranslation.v1"}),
                move |world| {
                    let Some(context) = world["executionContextId"].as_u64() else {
                        return;
                    };
                    call(
                        &core,
                        "Runtime.callFunctionOn",
                        json!({
                            "executionContextId":context,
                            "functionDeclaration":include_str!("translation.js"),
                            "arguments":[{"value":input}],
                            "returnByValue":true,
                            "silent":true,
                            "userGesture":false
                        }),
                        move |response| {
                            if let Some(value) = response.pointer("/result/value") {
                                done(value.clone());
                            }
                        },
                    );
                },
            );
        });
    });
}
