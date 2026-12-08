//! Lock all KeePassXC databases when the UKUI screen is actually locked.
//!
//! KeePassXC's built-in "lock on screen lock" misfires on UKUI: it also locks on
//! idle, blanking or screensaver, which is not a real lock. This daemon watches
//! the session bus for UKUI's genuine lock signal and triggers KeePassXC itself.

use futures_lite::StreamExt;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream};

/// KeePassXC's well-known bus name and the object path it exposes.
const KEEPASSXC_DEST: &str = "org.keepassxc.KeePassXC.MainWindow";
const KEEPASSXC_PATH: &str = "/keepassxc";

/// Interface name on current KeePassXC (2.6+).
const KEEPASSXC_IFACE: &str = "org.keepassxc.KeePassXC.MainWindow";
/// Interface name on older KeePassXC, kept as a fallback.
const KEEPASSXC_IFACE_LEGACY: &str = "org.keepassxc.MainWindow";

/// Rotate the log once it grows past 1 MiB.
const MAX_LOG_SIZE: u64 = 1024 * 1024;
/// Delay before reconnecting after the bus connection drops.
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// Format an epoch timestamp as local time, e.g. `2026-12-08 15:04:05 +0800`.
fn format_time(epoch: i64) -> String {
    // On all supported targets time_t is i64; naming it directly is deprecated in libc.
    let secs: i64 = epoch;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };

    // localtime_r handles the TZ database and DST for us.
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return epoch.to_string();
    }

    let offset_min = tm.tm_gmtoff / 60;
    let sign = if offset_min < 0 { '-' } else { '+' };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        sign,
        offset_min.abs() / 60,
        offset_min.abs() % 60,
    )
}

/// Append one line to the log, rotating it first when it is too large.
fn log(log_file: &Path, message: &str) {
    let timestamp = format_time(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
    );

    if let Ok(metadata) = fs::metadata(log_file) {
        if metadata.len() >= MAX_LOG_SIZE {
            let backup = log_file.with_extension("log.1");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(log_file, backup);
        }
    }

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_file) {
        let _ = writeln!(file, "[{}] {}", timestamp, message);
    }
}

/// Log file location: always the directory containing the binary,
/// all files of an install stay together.
fn log_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("keepassxc-lock.log")
}

/// Ask KeePassXC to lock every open database through the given interface.
async fn call_lock(conn: &Connection, interface: &str) -> zbus::Result<()> {
    conn.call_method(
        Some(KEEPASSXC_DEST),
        KEEPASSXC_PATH,
        Some(interface),
        "lockAllDatabases",
        &(),
    )
    .await
    .map(|_| ())
}

/// Try the current interface first, then the legacy one.
async fn lock_keepassxc(conn: &Connection, log_file: &Path) {
    log(log_file, "UKUI screen locked");

    match call_lock(conn, KEEPASSXC_IFACE).await {
        Ok(()) => log(log_file, "KeePassXC databases locked"),
        Err(modern_err) => match call_lock(conn, KEEPASSXC_IFACE_LEGACY).await {
            Ok(()) => log(log_file, "KeePassXC databases locked (legacy interface)"),
            Err(legacy_err) => log(
                log_file,
                &format!(
                    "Failed to lock KeePassXC: {}; legacy fallback: {}",
                    modern_err, legacy_err
                ),
            ),
        },
    }
}

/// Connect to the session bus and process UKUI lock signals until it fails.
async fn listen(log_file: &Path) -> zbus::Result<()> {
    let conn = Connection::session().await?;

    // Only `org.ukui.ScreenSaver.lock` on path `/` marks a real lock;
    // idle or blanking sends no such signal.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .path("/")
        .interface("org.ukui.ScreenSaver")
        .member("lock")
        .build()?;

    let mut signals = MessageStream::for_match_rule(rule, &conn, None).await?;

    log(
        log_file,
        &format!(
            "Monitoring org.ukui.ScreenSaver.lock, log: {}",
            log_file.display()
        ),
    );

    while let Some(message) = signals.next().await {
        match message {
            Ok(_) => lock_keepassxc(&conn, log_file).await,
            Err(e) => log(log_file, &format!("D-Bus message error: {}", e)),
        }
    }

    log(log_file, "D-Bus signal stream disconnected");
    Ok(())
}

/// Run forever, reconnecting whenever the bus connection drops.
fn main() {
    let log_file = log_path();

    loop {
        if let Err(e) = zbus::block_on(listen(&log_file)) {
            log(&log_file, &format!("Monitor error: {}", e));
        }
        log(&log_file, "Retrying in 3 seconds");
        thread::sleep(RETRY_DELAY);
    }
}