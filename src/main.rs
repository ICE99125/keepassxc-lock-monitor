//! Lock all KeePassXC databases when the UKUI screen is actually locked.
//!
//! KeePassXC's built-in "lock on screen lock" misfires on UKUI: it also locks on
//! idle, blanking or screensaver, which is not a real lock. This daemon watches
//! the session bus for UKUI's genuine lock signal and triggers KeePassXC itself.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::MatchRule;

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

/// Append one line to the log, rotating it first when it is too large.
fn log(log_file: &Path, message: &str) {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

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

/// Log file location: `$HOME/keepassxc-lock.log`, falling back to the exe directory.
fn log_path() -> PathBuf {
    let dir = env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("keepassxc-lock.log")
}

/// Ask KeePassXC to lock every open database through the given interface.
fn call_lock(conn: &Connection, interface: &str) -> zbus::Result<()> {
    conn.call_method(
        Some(KEEPASSXC_DEST),
        KEEPASSXC_PATH,
        Some(interface),
        "lockAllDatabases",
        &(),
    )
    .map(|_| ())
}

/// Try the current interface first, then the legacy one.
fn lock_keepassxc(conn: &Connection, log_file: &Path) {
    log(log_file, "UKUI screen locked");

    match call_lock(conn, KEEPASSXC_IFACE) {
        Ok(()) => log(log_file, "KeePassXC databases locked"),
        Err(modern_err) => match call_lock(conn, KEEPASSXC_IFACE_LEGACY) {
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
fn listen(log_file: &Path) -> zbus::Result<()> {
    let conn = Connection::session()?;

    // Only `org.ukui.ScreenSaver.lock` on path `/` marks a real lock;
    // idle or blanking sends no such signal.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .path("/")?
        .interface("org.ukui.ScreenSaver")?
        .member("lock")?
        .build();

    let mut signals = MessageIterator::for_match_rule(rule, &conn, None)?;

    log(
        log_file,
        &format!(
            "Monitoring org.ukui.ScreenSaver.lock, log: {}",
            log_file.display()
        ),
    );

    for message in signals.by_ref() {
        match message {
            Ok(_) => lock_keepassxc(&conn, log_file),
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
        if let Err(e) = listen(&log_file) {
            log(&log_file, &format!("Monitor error: {}", e));
        }
        log(&log_file, "Retrying in 3 seconds");
        thread::sleep(RETRY_DELAY);
    }
}