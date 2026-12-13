# SubBake 桌面端

`sbake-gui` 是单文件字幕工作台。首版支持 Linux Wayland 和 X11。批量处理、音视频转写、字幕编辑和终端 Agent 仍使用 [CLI](usage.md)。

## 构建与启动

安装 rustup 和系统依赖。以下依赖包括 Mesa Vulkan 驱动，使用厂商驱动的机器可沿用现有 Vulkan 环境。文件选择器需要可用的会话 D-Bus、`xdg-desktop-portal` 和适合桌面环境的后端（如 GTK 或 KDE）。中文界面需要中文字体。

**Fedora**

```bash
sudo dnf install gcc gcc-c++ make cmake perl pkgconf-pkg-config \
  fontconfig-devel freetype-devel libxkbcommon-devel libxkbcommon-x11-devel \
  wayland-devel libX11-devel libxcb-devel vulkan-loader mesa-vulkan-drivers \
  xdg-desktop-portal google-noto-sans-cjk-fonts
```

**Ubuntu 24.04**

```bash
sudo apt update
sudo apt install build-essential pkg-config cmake libfontconfig1-dev libfreetype-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcb1-dev libvulkan1 mesa-vulkan-drivers xdg-desktop-portal fonts-noto-cjk
```

从仓库根目录进入 `desktop`，让 rustup 选中该目录的稳定工具链 1.100.0。首次编译 GPUI 需要下载独立的依赖集。

```bash
cd desktop
cargo run --locked -- ../sample.srt
# 可选，安装到 Cargo 的 bin 目录
cargo install --locked --path .
sbake-gui episode.srt
```

程序默认使用桌面会话提供的显示协议。在同时提供 Wayland 和 XWayland 的会话中，可以分别验证两条路径。

```bash
env -u DISPLAY sbake-gui episode.srt
env -u WAYLAND_DISPLAY sbake-gui episode.srt
```

若无法打开文件选择器，先检查桌面 Portal 服务。也可以拖放单个文件，或在启动时传入文件路径。若窗口无法创建，请从终端启动以查看错误，并确认显示会话和 Vulkan 驱动可用。

## 翻译一个文件

1. 点击「打开字幕」或按 Ctrl+O，选择 SRT、VTT、ASS、SSA、TTML、DFXP 或 TXT。打开后自动离线质检。点击「质量检查」中的问题可跳到对应字幕，点击字幕行可展开全文。
2. 在右侧选择 Profile、语言和翻译模式，按需开启双语输出。工作台的临时更改在切换 Profile 时重置。未配置真实后端时，Mock 仅为原文添加模拟标记。
3. 检查输出路径，按需点击「更改」。默认在原文件旁保存，例如 `episode.translated.srt` 或 `episode.bilingual.srt`。自选路径需保留当前输出格式的扩展名。
4. 点击开始按钮或按 Ctrl+Enter。目标已存在时需在底栏确认覆盖，原文件不能作为目标。按 Esc 请求取消。关闭窗口时，程序会等待当前任务安全结束。取消不能撤回已发出的服务请求。
5. 成功后自动写入文件。工作台显示只读的原译文对照和译文质检结果，可点「定位文件」打开所在位置。若配置启用了试运行，只生成计划。

## 配置与认证

设置页显示当前文件路径，沿用 CLI 的 v3 TOML。依次查找用户配置（Linux 通常为 `$XDG_CONFIG_HOME/subbake/config.toml` 或 `~/.config/subbake/config.toml`）、启动目录的 `subbake.toml` 和 `.subbake.toml`。找不到配置时，首次保存会创建用户配置。解析失败时仍可离线预览和质检，修复文件后点击「重新读取配置」。

- 在「模型后端」选择「＋ 新增」或已有后端。名称用于 Profile 引用，后端 ID、模型、API 格式和服务地址按提供方填写。密钥字段仅填写环境变量名，例如 `OPENAI_API_KEY`。启动进程需继承该变量。已有明文密钥保持隐藏并优先使用，切换认证方式前需在配置文件中移除旧密钥。
- 在「Profile」选择翻译和审校后端，可将该 Profile 设为默认。每页修改后先保存再切换页面。保存会验证配置并原子替换文件，保留注释和表单以外的字段。
- 在「翻译偏好」选择全局默认或具体 Profile，设置语言、策略、并发、缓存和断点续跑。语言可使用 `Auto`（仅源语言）、`en`、`zh-Hans` 等。
- 在「连接测试」选择已保存的配置，测试其翻译后端。真实服务可能产生请求费用。配置格式和命令行选项见[使用说明](usage.md)。

## 分层和验证

根工作区使用 Rust 1.97.0，MSRV 为 1.88。桌面工作区单独锁定 GPUI 0.3 和 Rust 1.100.0。请分别在两个目录执行 Cargo，避免从根目录指定桌面 manifest 时误用根工具链。CLI 的 GNU 和 musl 发布流程无需图形依赖。

`subbake-app` 为两个前端提供强类型同步用例。它复用 Core 和 Adapters 的请求、配置和错误类型，负责质量门槛、报告落盘和任务上下文。CLI 负责参数、信号、输出和退出码。Agent 保持原有审批、沙箱、会话与撤销路径。

桌面端的 GPUI Workspace 管理视图和会话状态。后台线程接收独立任务 ID 和取消令牌，通过容量为 1 的通道合并进度，最终结果取代待处理的进度。字幕与质检列表只渲染可见行。单文件对照取自管线渲染双语字幕前的结构化结果，不需要再次解析输出文件。

```bash
# 根目录
cargo test --workspace --locked
cargo check --locked -p subbake-cli --no-default-features
cargo +1.88.0 check --workspace --locked --all-targets

cd desktop
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
# Ubuntu 另需 xvfb、xauth、xdotool 和 weston
xvfb-run -a -s "-screen 0 1280x900x24" bash ../scripts/ci/desktop_smoke.sh
xvfb-run -a -s "-screen 0 1280x900x24" bash ../scripts/ci/desktop_smoke.sh wayland
```

桌面 CI 在 Xvfb 和嵌套的 Weston 会话中分别加载样例、触发 Mock 翻译并检查输出和源文件。Wayland 测试会清除 GUI 进程的 `DISPLAY`，确保它直接连接 Wayland。文件选择器、输入法和拖放需要在真实桌面会话中另行验证。
