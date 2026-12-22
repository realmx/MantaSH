# MantaSH

![MantaSH 双翼标志](assets/wings/mantash.png)

[English](README.en.md)

**MantaSH** 是用 Rust 和 GPUI 构建的原生 SSH 工作台。在同一个窗口里，可以使用本地终端、连接 SSH、通过 SFTP 管理和编辑文件，并查看 Linux 主机的资源用量。

[![Checks](https://github.com/realmx/mantash/actions/workflows/ci.yml/badge.svg)](https://github.com/realmx/mantash/actions/workflows/ci.yml) [![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

![SSH 工作区：上方查看网关日志，下方管理 SFTP 文件，右侧显示系统资源和网络收发趋势](assets/screenshots/ssh-workspace.png)

*SSH 工作区 · 黑夜主题，使用示例数据。* [查看分屏、编辑、上传与设置](#界面预览)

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

**本地分屏** · 左侧查看 Git 变更和测试输出，右侧同时跟踪前端开发服务器和后台任务。

![本地标签中左右分屏，右侧再分成上下两个终端，三个窗格分别显示当前目录](assets/screenshots/local-workspace.png)

**在线编辑** · 从上方工作区选中的 `gateway.toml` 打开编辑器，核对路径、编码和行号。

![远程配置文件编辑器，显示 UTF-8 编码、格式化、放弃草稿和保存按钮](assets/screenshots/ssh-editor.png)

**批量上传** · 逐项核对文件名和大小，移除不需要的文件。默认不覆盖同名文件。

![六个待上传文件及各自大小，允许覆盖同名普通文件选项未勾选](assets/screenshots/ssh-transfer.png)

**设置** · 分别调整界面与终端字号，在预览区查看字体效果。

![黑夜主题和中文已选中，界面字号 14 px，终端使用 12 px Menlo 和 zsh](assets/screenshots/settings-version.png)

以上图片由 macOS 上的原生 GPUI 界面离屏渲染，使用隔离的示例数据。点击图片可查看 2× 原图。[生成与核对说明](docs/acceptance.md#readme-原生截图)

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
