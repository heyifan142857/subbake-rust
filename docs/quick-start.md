# SubBake 快速上手

本文集中给出 SubBake 的配置与常用操作示例。命令的完整参数以已安装的二进制为准：

```bash
sbake --help
sbake <COMMAND> --help
```

SubBake 仅支持 Linux。CLI、交互式终端 Agent 和桌面端 Studio 共用同一套业务配置，但入口和适用场景不同：

| 入口 | 启动方式 | 适用场景 |
| --- | --- | --- |
| 非交互式 CLI | `sbake <COMMAND>` | 单文件处理、批处理、脚本和 CI |
| 交互式终端 Agent | `sbake` 或 `sbake agent` | 对话式规划、计划确认、会话恢复和撤销 |
| 桌面端 Studio | `sbake-gui` | 字幕预览与校对、剧集队列、媒体轨道导入和 Agent 审批 |

## 外部依赖

预编译包只包含 `sbake`。按需安装以下系统工具：

- **FFmpeg**：媒体检查、内嵌字幕处理和语音转写必需（提供 `ffmpeg` 与 `ffprobe`）。安装命令见 [FFmpeg 说明](usage.md#ffmpeg-for-media-operations)。
- **bubblewrap**：终端 Agent 的命令沙箱需要。
- **Tesseract**：PGS、VobSub、DVB 等位图字幕 OCR 需要，并需安装源语言对应的识别数据。见 [Tesseract 说明](usage.md#tesseract-for-bitmap-subtitles)。
- **uv、Python 3 与本地语音模型**：本地 Qwen3-ASR 转写需要。见[本地语音模型](#本地语音模型)。

## 配置模型服务

### 配置文件位置与优先级

使用 `--config <PATH>` 可直接指定配置文件。未指定时按以下顺序选择第一个存在的文件；如果用户配置只包含桌面端偏好而没有 backend、profile 或业务设置，SubBake 会改用项目目录中的配置：

1. `$XDG_CONFIG_HOME/subbake/config.toml`（未设置时为 `~/.config/subbake/config.toml`）
2. 当前目录的 `subbake.toml`
3. 当前目录的 `.subbake.toml`

配置文件内部的覆盖顺序（内置默认值、`[defaults]`、profile、CLI 参数）见[配置发现与优先级](usage.md#discovery-and-precedence)。

也可以用 `sbake config migrate --config PATH` 将旧版 v3 配置升级到 v4。迁移会先备份原文件，不会自动下载模型。

### 最小配置示例

下面是一份最小的 v4 配置。`api_format` 支持 `openai_chat`、`openai_responses`、`anthropic_messages` 和 `gemini_generate_content`。更多 backend、审校模型、profile 和转写配置见[完整配置示例](usage.md#generic-version-3-configuration)。

```toml
version = 4
default_profile = "default"

[backends.primary]
id = "provider-id"
model = "translation-model"
api_format = "openai_chat"
base_url = "https://api.example.com/v1"
api_key_env = "SUBBAKE_PROVIDER_API_KEY"

[profiles.default]
translator = "primary"

[profiles.default.translation]
source_language = "Auto"
target_language = "Chinese"
mode = "turbo"
ocr_correction = "auto"
model_repair = true
```

API 密钥建议通过环境变量提供，不要写入仓库或命令行参数。CLI 不会自动加载项目目录中的 `.env` 文件：

```bash
export SUBBAKE_PROVIDER_API_KEY="your-api-key"
sbake provider check --profile default
```

### 在桌面端配置

桌面端与 CLI 共用用户配置。打开 **Settings → Providers** 后，可粘贴密钥并点击 **Test & fetch models** 获取模型列表；**Test generation** 会发送一次可能计费的生成请求。密钥默认由 Linux Secret Service 保管，TOML 只记录引用；无桌面密钥环会话时，可在 **Advanced** 中改用环境变量。详细步骤见[桌面端服务商配置](desktop.md#set-up-a-provider)。

桌面外观和终端偏好保存在用户配置的 `[desktop]` 区段，CLI 会忽略该区段。最近打开记录和工作区进度独立保存，桌面端不再读取或迁移旧的 `studio.json`。

## CLI 操作示例

### 交互式终端 Agent

```bash
# 启动新会话
sbake
# 等价于
sbake agent

# 恢复最近会话或指定会话
sbake resume
sbake resume SESSION_ID
```

常用交互命令包括 `/profile`、`/model`、`/plan`（或 Shift+Tab）、`/undo`、`/sessions` 和 `/help`。变更计划与高风险命令需要确认。完整控制说明见[交互式 Agent 文档](usage.md#interactive-agent)。

### 翻译字幕

```bash
# 翻译单个字幕
sbake translate episode.srt --target-lang Chinese

# 批量翻译目录中的字幕
sbake batch ./subtitles --target-lang Chinese

# 输出双语字幕并指定格式
sbake translate episode.ass \
  --target-lang Chinese \
  --bilingual \
  --output-format ass \
  --output episode.bilingual.ass
```

`translate` 只处理字幕、文本文件或媒体中的文本/位图字幕轨，不会隐式转写音视频。没有可用字幕轨时请改用 `transcribe` 或 `pipeline`。

更多示例：

- [双语输出、试运行、缓存与断点续跑](usage.md#translate-subtitle-files)
- [内嵌文本或位图字幕轨翻译](usage.md#translate-an-embedded-subtitle-stream)
- [批量目录、递归与失败重试](usage.md#batch-translation)
- [带差异预览的字幕润色](usage.md#safely-edit-translated-subtitles)

### 本地语音模型

首次使用本地转写前，需要安装 uv、FFmpeg 和 Python 3。安装器会创建隔离的 Python 3.12 CPU 环境；如需 CUDA 环境或自定义模型目录，可设置 `SUBBAKE_ASR_PYTHON` 和 `SUBBAKE_MODELS`。

```bash
sbake models list
sbake models install qwen3-asr-0.6b
sbake models install qwen3-forced-aligner-0.6b
sbake models verify qwen3-asr-0.6b
```

模型管理与运行时细节见[本地语音模型文档](usage.md#local-speech-models)。

### 转写与转写后翻译

```bash
# 只转写音视频为字幕
sbake transcribe interview.mp4 --model qwen3-asr-0.6b

# 转写后继续翻译
sbake pipeline interview.mp4 --model qwen3-asr-0.6b --target-lang Chinese
```

分段策略、语言检测、sidecar 输入和缓存行为见[语音转写](usage.md#transcription)与[转写翻译流水线](usage.md#transcription-and-translation-pipeline)。

### 质量检查与评估

```bash
# 检查字幕时间轴与可读性
sbake qa episode.srt

# 与参考字幕做离线对照
sbake evaluate candidate.srt reference.srt

# 在输出前启用质量门禁
sbake translate episode.srt --qa-fail-on warning
```

更多检查阈值与 JSON 输出见[字幕质量命令](usage.md#subtitle-quality-commands)。

## 桌面端操作示例

### 从源码运行

桌面端基于 GPUI，支持 Wayland 和 X11。先按[桌面端构建说明](desktop.md#build-and-run)安装系统开发依赖，再在仓库根目录执行：

```bash
# 打开单个字幕文件
cargo run --locked -p subbake-desktop -- sample.srt

# 打开剧集目录
cargo run --locked -p subbake-desktop -- /path/to/series

# 可选：安装到 Cargo bin 目录，之后直接运行 sbake-gui
cargo install --locked --path desktop
sbake-gui episode.srt
```

如需 DEB 或 RPM 安装包，可使用 `scripts/package/studio.sh`，见[原生安装包说明](desktop.md#native-packages)。命令行和桌面端共用根目录的 Cargo 工作区、工具链和锁文件；默认构建不包含桌面端，构建桌面端时需指定 `-p subbake-desktop`。

### 常用入口与快捷键

- `Ctrl+O` 打开单文件；`Ctrl+Shift+O` 打开剧集目录；`Ctrl+P` 按名称筛选或重新打开最近项目。
- 打开剧集目录后只会列出文件；选择视频并点击 **Check tracks** 后，才检查媒体轨道并选择内嵌字幕提取或音频转写。
- `Ctrl+Enter` 开始翻译；右侧选项面板可切换 profile、语言、模式、双语输出和目标路径。
- `Ctrl+B` 切换剧集侧栏，`Ctrl+J` 打开 Agent，`Ctrl+,` 打开设置，`Ctrl` + 反引号键打开内置终端。
- 剧集队列、暂停与恢复、断点续跑和输出目录规则见[剧集目录](desktop.md#series-folders)。
