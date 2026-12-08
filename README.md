# keepassxc-lock-monitor

Fixes the **false database lock** you get when KeePassXC's "lock databases when the screen locks" is enabled on Kylin Linux with the UKUI desktop.

On UKUI, KeePassXC's built-in check is unreliable: the screen is not actually locked — it is merely idle, showing a screensaver, or blanked — yet the database gets locked, and the unlock dialog pops up all day. Turning that switch off instead leaves the database unprotected when you do lock the screen.

This tool splits the two concerns: **turn the built-in option off and let this daemon listen for the signal UKUI emits only on a real screen lock**, so the database is locked when the screen really locks and left alone otherwise. It is a single 170-line Rust file, runs in the background, and has no UI.

## How it works

1. Listen on the session bus for `org.ukui.ScreenSaver` → `lock` (path `/`). UKUI emits it only on a real screen lock; idle or blanking does not trigger it.
2. On that signal, call KeePassXC's D-Bus method to lock all databases:
   - `org.keepassxc.KeePassXC.MainWindow.lockAllDatabases` (object path `/keepassxc`) first
   - fall back to the legacy `org.keepassxc.MainWindow.lockAllDatabases` for older builds
3. If the D-Bus connection drops, the daemon reconnects after 3 seconds instead of dying on one error.
4. Logs stay with the binary: `keepassxc-lock.log` in the program directory, rotating to `keepassxc-lock.log.1` past 1 MB. Lines carry local time, e.g. `[2026-12-08 19:19:45 +0800]`.

Everything stays on the local session bus: no network access, no password content is ever read.

## Read this first

**Disable KeePassXC's own lock-on-screen-lock setting**: Settings → Security → uncheck "Lock database when screen locker is activated" (wording varies by version).

Otherwise the built-in logic still runs, the false locks continue, and this tool makes no difference.

## Build

[build_ubuntu20.sh](build_ubuntu20.sh) produces a **fully static** binary (musl target, `+crt-static`, no ELF interpreter, no glibc or `.so` dependency). Build once, run it on any x86_64 Kylin / Ubuntu version.

```bash
bash build_ubuntu20.sh
# output: dist/keepassxc-lock-monitor
```

The script handles:

- installing a recent toolchain via rustup (the distro rustc 1.41 is too old for zbus 6)
- adding the `x86_64-unknown-linux-musl` target
- clearing any `musl-gcc` linker override, which would otherwise produce a fake-static binary that needs `/lib/ld-musl-x86_64.so.1` and fails with "No such file or directory" on systems without it
- verifying with `readelf -l` that the output really has no `INTERP` segment

Dependencies stay minimal: `zbus` 6.6 with its built-in runtime (no tokio), plus `libc` for local time formatting. The release binary is about 900 KB.

Manual build elsewhere:

```bash
cargo build --release --target x86_64-unknown-linux-musl
```

## Install

You can also grab a prebuilt static binary from [Releases](../../releases).

Put the binary anywhere (the script example uses `/opt/keepassxc/keepassxc-lock-monitor`) and register it as a login autostart entry:

```bash
sudo install -m 0755 dist/keepassxc-lock-monitor /opt/keepassxc/
bash install_autostart.sh /opt/keepassxc/keepassxc-lock-monitor
```

This writes `~/.config/autostart/keepassxc-lock-monitor.desktop`, so it starts with the desktop session — no window, no tray icon.

The log is created next to the binary, so give that directory to your user (or install somewhere you own) if you do not run it as root:

```bash
sudo chown "$USER" /opt/keepassxc
```

Verify after logging back in:

```bash
pgrep -af keepassxc-lock-monitor
tail -f /opt/keepassxc/keepassxc-lock.log
```

Lock the screen once and the log should show:

```
[2026-12-08 19:19:45 +0800] UKUI screen locked
[2026-12-08 19:19:45 +0800] KeePassXC databases locked
```

Idle or blanked screen produces no new lines — that is the difference from the built-in behaviour.

## Uninstall

```bash
rm -f ~/.config/autostart/keepassxc-lock-monitor.desktop
pkill -f keepassxc-lock-monitor
sudo rm -f /opt/keepassxc/keepassxc-lock-monitor
```

## Troubleshooting

| Symptom | Cause |
| --- | --- |
| Database still locks unexpectedly | KeePassXC's own "lock on screen lock" is still enabled; both mechanisms run |
| Log stops at `Monitoring ...`, nothing on screen lock | Not a UKUI session, or the screensaver service is named differently. Check with `dbus-monitor --session interface=org.ukui.ScreenSaver` while locking |
| Log shows `Failed to lock KeePassXC` | KeePassXC is not running, or this version uses a different D-Bus interface name |
| No log file appears next to the binary | The program directory is not writable by the user running the monitor |
| Running the binary reports "No such file or directory" | It is not truly static; check whether a musl linker override was left in place during the build |