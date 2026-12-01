#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use cqc_adapters::{FileDiscovery, FileReportStore, WorkspaceReview};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let reports = Arc::new(FileReportStore::new()?);
    let sweep = tokio::spawn(sweep_reports(reports.clone()));
    let executable = std::env::current_exe()?;
    let package = executable
        .parent()
        .expect("executable directory")
        .to_owned();
    let result = cqc_mcp::serve_stdio(
        FileDiscovery::new(package.clone()),
        WorkspaceReview::new(package),
        reports,
    )
    .await;
    sweep.abort();
    result
}

async fn sweep_reports(reports: Arc<FileReportStore>) {
    let interval = Duration::from_secs(60);
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    loop {
        timer.tick().await;
        let reports = reports.clone();
        let _ = tokio::task::spawn_blocking(move || reports.expire_reports()).await;
    }
}
