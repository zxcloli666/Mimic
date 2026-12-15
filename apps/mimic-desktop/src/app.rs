use crate::ipc::{UiEvent, build_ipc_handler};
use mimic_core::AppDirs;
use mimic_launcher::LaunchManager;
use mimic_store::ProfileStore;
use mimic_ui::UiController;
use std::error::Error;
use std::sync::Arc;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

pub fn run() -> Result<(), Box<dyn Error>> {
    let data_root = AppDirs::default_data_root();
    let db_path = data_root.join("mimic.db");
    let store = ProfileStore::open(&db_path)?;
    let launcher = LaunchManager::new(data_root.clone());
    let controller = Arc::new(UiController::new(store, launcher, data_root));

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if let Err(err) = runtime.block_on(controller.start_vault_bridge()) {
        tracing::warn!(error = %err, "failed to start local vault bridge server");
    }

    let event_loop = EventLoopBuilder::<UiEvent>::with_user_event().build();
    crate::icon::set_macos_dock_icon();
    crate::macos_menu::install_macos_menu();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Mimic")
        .with_window_icon(crate::icon::load_window_icon())
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(960.0, 640.0))
        .build(&event_loop)?;

    let builder = WebViewBuilder::new()
        .with_html(mimic_ui::render_index_html())
        .with_ipc_handler(build_ipc_handler(
            Arc::clone(&controller),
            runtime.handle().clone(),
            proxy,
        ));

    let webview = build_webview(builder, &window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep_runtime = &runtime;
        let _keep_window = &window;

        match event {
            Event::NewEvents(StartCause::Init) => {
                crate::macos_menu::install_macos_menu();
            }
            Event::UserEvent(UiEvent::Response(json)) => {
                let script = format!("window.__mimicReceive({json})");
                if let Err(err) = webview.evaluate_script(&script) {
                    tracing::warn!(error = %err, "failed to deliver IPC response to webview");
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                controller.launch_manager().stop_all();
                controller.shutdown_vault_bridge();
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                controller.launch_manager().stop_all();
                controller.shutdown_vault_bridge();
            }
            _ => {}
        }
    });
}

#[cfg(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android"
))]
fn build_webview(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    builder.build(window)
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android"
)))]
fn build_webview(builder: WebViewBuilder<'_>, window: &Window) -> Result<WebView, Box<dyn Error>> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    let vbox = window
        .default_vbox()
        .ok_or("tao GTK window did not provide default vbox")?;
    Ok(builder.build_gtk(vbox)?)
}
