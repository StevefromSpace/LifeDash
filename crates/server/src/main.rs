//! LifeDash in the browser: runs the local server on its own (no window).

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let result = match lifedash_server::prepare(lifedash_server::ui_dir()) {
        Ok(server) => server.serve().await,
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("LifeDash can't start: {e}");
            ExitCode::FAILURE
        }
    }
}
