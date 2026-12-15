use mimic_ui::{UiController, UiResponse};
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use tokio::runtime::Handle;
use wry::http::Request;

#[derive(Debug)]
pub enum UiEvent {
    Response(String),
}

pub fn build_ipc_handler(
    controller: Arc<UiController>,
    runtime: Handle,
    proxy: EventLoopProxy<UiEvent>,
) -> impl Fn(Request<String>) + 'static {
    move |request: Request<String>| {
        let body = request.body().clone();
        let ctrl = Arc::clone(&controller);
        let tx = proxy.clone();

        runtime.spawn(async move {
            let response = ctrl.handle_json(&body).await;
            let json = serialize_response(&response);
            let _ = tx.send_event(UiEvent::Response(json));
        });
    }
}

fn serialize_response(response: &UiResponse) -> String {
    let raw = match serde_json::to_string(response) {
        Ok(text) => text,
        Err(err) => {
            let fallback = UiResponse::failure(response.id.clone(), err.to_string());
            serde_json::to_string(&fallback)
                .unwrap_or_else(|_| "{\"id\":null,\"ok\":false,\"error\":\"serialization error\"}".to_string())
        }
    };
    raw.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
