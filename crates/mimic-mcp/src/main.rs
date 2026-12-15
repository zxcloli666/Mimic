use mimic_core::AppDirs;
use mimic_mcp::{McpContext, McpServer};
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let data_root = AppDirs::default_data_root();
    let ctx = match McpContext::open(data_root) {
        Ok(ctx) => ctx,
        Err(err) => {
            eprintln!("mimic-mcp failed to initialize: {err}");
            return ExitCode::FAILURE;
        }
    };

    let server = McpServer::new(ctx);
    if let Err(err) = server.serve_stdio().await {
        eprintln!("mimic-mcp exited with error: {err}");
        server.shutdown().await;
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
