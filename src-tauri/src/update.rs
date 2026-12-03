use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogBuilder, MessageDialogButtons, MessageDialogKind,
};
use tauri_plugin_updater::{Update, UpdaterExt};

static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Offers a newer release if there is one, then downloads it, installs it and restarts.
/// `manual` (the menu item) also reports "up to date" and check errors; the launch check only logs them.
/// Install errors are always shown, since the user asked for the install.
/// deb/rpm/Arch installs find no matching entry in latest.json and update through their package manager.
pub async fn check(app: AppHandle, manual: bool) {
    if IN_FLIGHT.swap(true, Ordering::SeqCst) {
        if manual {
            dialog(&app, "An update check is already in progress.".into())
                .title("Check for Updates")
                .show(|_| {});
        }
        return;
    }
    run(&app, manual).await;
    IN_FLIGHT.store(false, Ordering::SeqCst);
}

async fn run(app: &AppHandle, manual: bool) {
    let update = match find(app).await {
        Ok(Some(update)) => update,
        Ok(None) => {
            if manual {
                dialog(
                    app,
                    format!(
                        "Selekt {} is the latest version.",
                        app.package_info().version
                    ),
                )
                .title("No Updates")
                .show(|_| {});
            }
            return;
        }
        Err(e) => {
            log::warn!("[updater] {e}");
            if manual {
                error(app, format!("Couldn't check for updates: {e}"));
            }
            return;
        }
    };
    if !ask(app, &update).await {
        return;
    }
    match install(app, &update).await {
        Ok(()) => app.restart(),
        Err(e) => error(
            app,
            format!("Couldn't install Selekt {}: {e}", update.version),
        ),
    }
}

async fn find(app: &AppHandle) -> tauri_plugin_updater::Result<Option<Update>> {
    app.updater()?.check().await
}

async fn ask(app: &AppHandle, update: &Update) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog(
        app,
        format!(
            "Selekt {} is available. You have {}.",
            update.version, update.current_version
        ),
    )
    .title("Update Available")
    .buttons(MessageDialogButtons::OkCancelCustom(
        "Install and Restart".into(),
        "Later".into(),
    ))
    .show(move |ok| {
        let _ = tx.send(ok);
    });
    rx.await.unwrap_or(false)
}

async fn install(app: &AppHandle, update: &Update) -> tauri_plugin_updater::Result<()> {
    let progress = |percent: Option<u64>, done: bool| {
        let _ = app.emit(
            "update-progress",
            json!({ "version": update.version, "percent": percent, "done": done }),
        );
    };
    progress(Some(0), false);
    let (mut received, mut last) = (0u64, Some(0));
    let result = update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let percent = total.filter(|t| *t > 0).map(|t| received * 100 / t);
                if percent != last {
                    last = percent;
                    progress(percent, false);
                }
            },
            || {},
        )
        .await;
    progress(None, true);
    result
}

fn error(app: &AppHandle, message: String) {
    dialog(app, message)
        .title("Update Failed")
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

/// Shown as a sheet on the focused window (else main, else any) rather than a detached system alert.
fn dialog(app: &AppHandle, message: String) -> MessageDialogBuilder<tauri::Wry> {
    let builder = app.dialog().message(message);
    let windows = app.webview_windows();
    let window = windows
        .values()
        .find(|w| w.is_focused().unwrap_or(false))
        .or_else(|| windows.get("main"))
        .or_else(|| windows.values().next());
    match window {
        Some(w) => builder.parent(w),
        None => builder,
    }
}
