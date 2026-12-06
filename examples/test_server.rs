//! The test MCP server over stdio: `cargo run --example test_server`, or
//! `faceplate connect -- target/debug/examples/test_server`.

#[path = "../tests/support/test_server.rs"]
mod test_server;

use rmcp::ServiceExt;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let service = test_server::TestServer
        .serve(rmcp::transport::stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}
