# MantaSH

![MantaSH 双翼标志](assets/wings/mantash.png)

[English](README.en.md)

**MantaSH** 是用 Rust 和 GPUI 构建的原生 SSH 工作台。在同一个窗口里，可以使用本地终端、连接 SSH、通过 SFTP 管理和编辑文件，并查看 Linux 主机的资源用量。

[![Checks](https://github.com/realmx/mantash/actions/workflows/ci.yml/badge.svg)](https://github.com/realmx/mantash/actions/workflows/ci.yml) [![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

## 安装

macOS 可用 Homebrew 安装；已安装最新版本时重复执行只会提示无需升级。更新使用 `brew upgrade --cask mantash`。

```sh
brew install realmx/taps/mantash --cask
```

也可从 [GitHub Releases](https://github.com/realmx/MantaSH/releases) 下载对应架构的包。macOS 打开 DMG 后将应用拖入 Applications；Windows 运行安装器。

| 平台 | 架构 | 发布包 |
|---|---|---|
| macOS | Apple Silicon | `MantaSH-X.Y.Z-macos-arm64.dmg` |
| macOS | Intel | `MantaSH-X.Y.Z-macos-x64.dmg` |
| Windows | x86 | `MantaSH-X.Y.Z-windows-x86-setup.exe` |
| Windows | x64 | `MantaSH-X.Y.Z-windows-x64-setup.exe` |
| Windows | ARM64 | `MantaSH-X.Y.Z-windows-arm64-setup.exe` |

`X.Y.Z` 对应发布 tag；每个包附有 `.sha256`。macOS 包仅 ad-hoc 签名、未经公证，首次打开可能被 Gatekeeper 拦截；核对来源后按[用户手册](docs/user-guide.md)使用系统“仍要打开”，不要关闭安全检查。Windows 安装器未签名，SmartScreen 可能提示确认；Windows 实机安装与运行尚未验收。不提供便携 ZIP。

## 核心能力

- 本地 PTY、多标签与 Shell 集成；每个本地标签最多 10 个左右、上下或混合窗格，SSH 不分屏。
- SSH 密码认证、主机指纹确认、断开重连和本机加密凭据；连接库支持搜索、排序、克隆、多选及 CSV 导入导出。
- SFTP 浏览、复制、移动、重命名、删除、上传下载、后台传输与记录；在线编辑支持不超过 8 MB 的普通文本、严格编码、会话内草稿及可撤销的基础格式化。
- SSH 共享命令历史，支持搜索、复制、填入和明确执行；Linux 远端提供资源、进程、端口详情及确认后的进程结束操作。
- 中英文、明暗主题、系统外观跟随、字体字号、工作区恢复，以及确认后下载、校验和安装的自动更新。

完整入口与限制见[功能与范围](docs/features.md)和[用户手册](docs/user-guide.md)。SSH 仅密码认证；旧式 RSA 主机密钥已追加兼容配置，真实旧版服务器仍待专项验收。目录上传、传输自动续传和重启后的编辑草稿恢复不在当前功能范围内。

## 开始使用

首次启动会打开本地 Shell。点击顶栏终端图标新建本地标签，或点击服务器图标打开主机库并添加 SSH 资料。首次连接或主机指纹变化时，请先通过可信渠道核对指纹。每个 SSH 标签独立显示终端、下方文件面板和右侧系统概览。专注模式可临时收起面板，或在本地分屏中放大当前窗格。

通过 `Cmd+K`（Windows `Ctrl+Shift+K`）快速切换会话或输入 `user@host:port` 临时连接。SSH 工具栏支持锁定当前终端输入；用过试用版的用户可在“主机库 → 导入”手动选择 `hosts.sqlite3`。见[快速跳转与输入保护](docs/user-guide.md#快速跳转与输入保护)。

连接资料支持 `name,host,port,username,password` 五列 CSV 导入导出。**导出的密码为明文，请按敏感文件处理。** 重启后本地标签启动新的 Shell，SSH 需手动重连，编辑草稿不保留。详见[用户手册](docs/user-guide.md)。

## 界面预览

以下五张是**早期界面的 macOS 原生窗口实拍**，使用当时的折峰标志和黑夜主题，不代表当前双翼标志与配色。拍摄使用隔离数据目录和真实回环 SSH/SFTP 服务，端口、临时路径和文件仅属于测试环境，不含生产凭据。窗口为 1280×800，图片保留 2× Retina 分辨率；拍摄构建与证据范围见[验收记录](docs/acceptance.md#readme-原生截图)。

![本地终端：黑夜主题与混合分屏](assets/screenshots/local-workspace.png)

![SSH 文件工作区：黑夜主题与行内文件操作](assets/screenshots/ssh-workspace.png)

![在线编辑：黑夜主题、行号、格式化与保存](assets/screenshots/ssh-editor.png)

![上传核对：文件大小与覆盖选项](assets/screenshots/ssh-transfer.png)

![设置：分组开关、主题与语言选中态](assets/screenshots/settings-version.png)

## 开发与发布

源码运行需要 Rust 1.89 或更新版本，以及对应平台的 C/C++ 工具链；首次构建需要下载依赖。平台准备见[开发文档](docs/development.md)。

```sh
git clone https://github.com/realmx/MantaSH.git
cd MantaSH
cargo run --locked
```

检查命令、专项测试和隔离原生 QA 统一见[开发与验证](docs/development.md#必做检查)。`Cargo.toml` 保持源码版本基线；源码变更推送到 `master` 后由 workflow 创建版本 tag 并派发发布，纯文档更新跳过。版本规则、签名和安装包流程见[发布文档](docs/release.md)。

## 文档与许可

[文档索引](docs/README.md)汇总用户手册、开发、架构、数据、平台和验收记录；另见[贡献指南](CONTRIBUTING.md)。项目采用 [GPL-3.0-or-later](LICENSE)，第三方许可见[第三方声明](THIRD_PARTY.md)。
