//! PARITY-002: download candles of a known instrument from Binance.
//!
//! Only the workspace's owner downloads. In connect mode the background
//! service owns it, and the command says so.

use tauri::State;

use crate::error::{AppError, AppResult};
use crate::market::download::{DownloadProgress, DownloadRequest, DownloadResult};
use crate::market::http::UreqFetcher;
use crate::{AppState, HostSnapshot};

/// `None` when it was cancelled.
#[tauri::command]
pub async fn download_candles(
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> AppResult<Option<DownloadResult>> {
    let _admitted = state.admission.admit()?;
    let HostSnapshot::Embedded { db, .. } = state.snapshot()? else {
        return Err(AppError::Other(
            "the background service owns the workspace; leave background mode before downloading"
                .into(),
        ));
    };
    let downloads = state.downloads.clone();
    let data_dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Nobody confirms a cost model in this form.
        downloads.run(&db, &data_dir, &UreqFetcher::for_binance(), &request, None)
    })
    .await
    .map_err(|error| AppError::Other(format!("download task failed: {error}")))?
}

/// `None` when no download is running.
#[tauri::command]
pub fn get_download_progress(state: State<'_, AppState>) -> Option<DownloadProgress> {
    state.downloads.progress()
}

#[tauri::command]
pub fn cancel_download(state: State<'_, AppState>) {
    state.downloads.cancel();
}
