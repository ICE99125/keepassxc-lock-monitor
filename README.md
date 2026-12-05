# keepassxc-lock-monitor

解决**银河麒麟（UKUI 桌面）下 KeePassXC「开启锁屏锁定数据库」后会误锁密码本**的问题。

KeePassXC 自带的「锁屏时锁定数据库」在 UKUI 上判断不准：屏幕并没有真正锁定，只是闲置、屏保或息屏，数据库就被锁掉了，一天到晚弹解锁框。而如果直接关掉这个开关，真正锁屏时密码本又完全不设防。

本工具的思路是把这两件事拆开：**关掉官方的锁屏锁定，改由本工具监听 UKUI 真正进入锁屏时才发出的信号**，从而做到「真的锁屏才锁密码本，没锁屏就不打扰」。约 100 行 Rust，常驻后台，无界面。

## 工作原理

1. 监听会话总线上的信号 `org.ukui.ScreenSaver` → `lock`（路径 `/`）——这是 UKUI 真正锁屏时才发出的信号，闲置息屏不会触发。
2. 收到信号后调用 KeePassXC 的 D-Bus 方法锁定所有数据库：
   - 首选 `org.keepassxc.KeePassXC.MainWindow.lockAllDatabases`（对象路径 `/keepassxc`）
   - 失败则回退到旧接口 `org.keepassxc.MainWindow.lockAllDatabases`，兼容不同版本
3. D-Bus 连接异常断开时，程序会在 3 秒后自动重连，不会因为一次报错就失效。
4. 运行日志写入 `~/keepassxc-lock.log`，超过 1 MB 自动轮转为 `keepassxc-lock.log.1`。

全程只在本地会话总线通信，不联网、不读取任何密码内容。

## 使用前必读

**请先在 KeePassXC 里关闭自带的锁屏锁定**：设置 → 安全 → 取消勾选「锁定数据库时锁定屏幕」/「系统锁屏时锁定数据库」（不同版本文案略有差异）。

否则官方逻辑仍会生效，误锁问题不会消失，本工具也就失去了意义。

## 编译

推荐用 [build_ubuntu20.sh](build_ubuntu20.sh) 直接产出**完全静态链接**的二进制文件（musl target，`+crt-static`，产物不含 ELF interpreter，不依赖 glibc 或任何 `.so`），编译一次即可在同为 x86_64 的各种麒麟 / Ubuntu 版本上运行。

```bash
bash build_ubuntu20.sh
# 产物：dist/keepassxc-lock-monitor
```

脚本会自动处理：

- 通过 rustup 安装新版工具链（发行版自带的 rustc 1.41 太旧，zbus 4 无法编译）
- 添加 `x86_64-unknown-linux-musl` target
- 清除 `musl-gcc` linker 覆盖，避免链出依赖 `/lib/ld-musl-x86_64.so.1` 的伪静态产物（这种产物在没有 musl 动态链接器的系统上会直接报“没有那个文件或目录”）
- 编译结束后用 `readelf -l` 校验产物确实没有 `INTERP` 段

其他环境也可以手动编译：

```bash
cargo build --release --target x86_64-unknown-linux-musl
```

## 安装

也可以直接从 [Releases](../../releases) 下载预编译好的静态二进制。

把二进制放到任意位置（脚本默认 `/opt/keepassxc/keepassxc-lock-monitor`），然后注册为登录自启动：

```bash
sudo install -m 0755 dist/keepassxc-lock-monitor /opt/keepassxc/
bash install_autostart.sh /opt/keepassxc/keepassxc-lock-monitor
```

脚本会写入 `~/.config/autostart/keepassxc-lock-monitor.desktop`，登录桌面后自动拉起，无窗口、不占托盘。

重新登录后验证：

```bash
pgrep -af keepassxc-lock-monitor
tail -f ~/keepassxc-lock.log
```

锁一次屏，日志里应出现：

```
[...] UKUI screen locked
[...] KeePassXC databases locked
```

平时只是闲置、息屏时，日志不会有新记录——这正是与官方实现的区别。

## 卸载

```bash
rm -f ~/.config/autostart/keepassxc-lock-monitor.desktop
pkill -f keepassxc-lock-monitor
sudo rm -f /opt/keepassxc/keepassxc-lock-monitor
```

## 排错

| 现象 | 原因 |
| --- | --- |
| 数据库仍被误锁 | KeePassXC 自己的「锁屏锁定数据库」没关，两个机制同时在跑 |
| 日志只有 `Monitoring ...`，锁屏后没有反应 | 桌面环境不是 UKUI，或屏保服务名不同，可先用 `dbus-monitor --session interface=org.ukui.ScreenSaver` 确认锁屏时是否有 `lock` 信号 |
| 日志出现 `Failed to lock KeePassXC` | KeePassXC 没在运行，或当前版本的 D-Bus 接口名不同 |
| 执行二进制报“没有那个文件或目录” | 产物不是真正的静态链接，检查编译时是否残留 musl linker 覆盖 |
