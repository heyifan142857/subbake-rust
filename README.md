# SubBake

SubBake 是一个用 Rust 编写的字幕翻译与音视频转写工具，面向批量处理、断点续跑和稳定输出校验的字幕工作流。它同时提供非交互式 CLI、交互式终端 Agent 和 GPUI 桌面端 Studio。

> 项目目前处于预览阶段，命令和配置仍可能调整。建议在重要任务中保留原始文件，并先用少量内容验证配置。

## 主要功能

- 翻译 SRT、VTT、ASS/SSA、TTML/DFXP 和 TXT，保留 ID、时间轴与格式标记校验
- 提取并翻译媒体容器中的内嵌字幕轨（含位图字幕 OCR），并通过本地 Qwen3-ASR 转写音视频
- 支持批量翻译、请求缓存、失败重试、断点续跑、术语表和翻译记忆
- 提供 `economy`（低成本大批量）、`turbo`（默认，速度与一致性平衡）和 `cinema`（上下文与审校优先）三种翻译策略
- 提供字幕质量检查、离线对照评估，以及带差异预览的安全润色
- 提供计划确认、会话恢复和撤销机制，Agent 写操作受文件安全规则约束

## 字幕翻译性能实测

### 长片字幕（私有样本）

约 112 分钟的英文电影，1,137 条字幕。使用同一份英文 SRT 和 DeepSeek Flash，每种模式各跑一次，独立初始化本地缓存。计时包含字幕解析、翻译、审校和导出，不含音频转写。仅公开汇总数据。

| 指标 | Economy | Turbo | Cinema |
|---|---:|---:|---:|
| 字幕条数 | 1,137 | 1,137 | 1,137 |
| 翻译批次 | 8 | 12 | 408 |
| 总耗时 | 41.415 秒 | 44.513 秒 | 335.943 秒 |
| API 请求数（有用量记录） | 8 | 12 | 494 |
| Input Tokens | 21,095 | 32,358 | 950,439 |
| Output Tokens | 13,686 | 14,436 | 40,855 |
| 服务端缓存命中 Token | 2,304 | 3,328 | 178,688 |
| 按用量核算的费用 | ¥0.14716 | ¥0.17368 | ¥1.87749 |
| 最终格式校验失败条数 | 0 | 0 | 0 |
| 片内人名不一致次数（106 处） | 13 | 4 | 0 |
| 模型审校条数 | 0 | 0 | 1,137 |
| QA 警告数 | 4 | 4 | 5 |

检查序号、时间码、非空文本和标签序列。选取 5 个高频人名，按每种模式下偏离各自最常见译法的出现次数计分，106 处均匹配。QA 警告另计，涉及重复对白、阅读速度或行长。本次 Cinema 按场景切分，平均每个翻译批次仅 2.79 条，译名最一致，耗时和用量也最高。单片结果不能代表所有影片的翻译质量。

Cinema 在 224 个翻译批次后触发请求上限并续跑，耗时为两段进程用时之和。用量已补计首段原文纠错的 1 次请求（输入 230、输出 16）。未返回有效用量的尝试不计入请求及费用。费用按[测试时段官方人民币高峰价](https://api-docs.deepseek.com/zh-cn/quick_start/pricing/)核算，未经账单核对。

### 短样本（公开可复现）

使用 [Night Shift 原创样本](benchmarks/dialogue/night-shift.srt) 的 108 条英文字幕，在同一台机器上调用 DeepSeek Flash 翻译为简体中文。每种模式独立运行 3 次，轮换执行顺序。耗时、请求数、Token 和费用取单轮中位数，错误数展示三轮合计。

| 指标 | Economy | Turbo | Cinema |
|---|---:|---:|---:|
| 每轮字幕条数 | 108 | 108 | 108 |
| 总耗时 | 7.496 秒 | 7.882 秒 | 20.000 秒 |
| 模型 API 请求次数 | 1 | 2 | 15 |
| Input Tokens | 1,999 | 3,088 | 42,034 |
| Output Tokens | 1,234 | 1,505 | 3,037 |
| 按实际用量核算的费用 | ¥0.01039 | ¥0.01295 | ¥0.09551 |
| 格式校验失败（3 轮共 324 条） | 0 | 0 | 0 |
| 片内人名不一致（3 轮共 69 处） | 0 | 1 | 0 |
| 保留英文人名（3 轮共 69 处） | 0 | 0 | 46 |

Economy 在这个短样本上一次请求即可完成翻译。Cinema 每轮逐条审校，三轮中有两轮保留了所有英文人名。Turbo 第二轮第 106 条将 Felix 的译名从“菲利克斯”变为“费利克斯”。结构和译名一致性指标无法代表整体翻译质量。

费用根据服务端返回的用量、缓存命中和测试时段的公开价格核算，未取得逐请求账单。详见[环境与复现步骤](benchmarks/dialogue/README.md)、[逐轮结果](benchmarks/dialogue/REPORT.md)和[原始输出](benchmarks/dialogue/results/)。

## 使用入口

| 入口 | 命令 | 适合场景 | 详细文档 |
| --- | --- | --- | --- |
| 命令行 CLI | `sbake <COMMAND>` | 单文件/批量处理、脚本与自动化 | [CLI 使用文档](docs/usage.md) |
| 终端 Agent | `sbake` 或 `sbake agent` | 对话式交互、计划审批、会话恢复与撤销 | [终端 Agent](docs/usage.md#interactive-agent) |
| 桌面端 Studio | `sbake-gui` | 字幕预览与校对、剧集队列、模型与 Agent 管理 | [桌面端文档](docs/desktop.md) |

`translate` 只处理字幕、文本文件或媒体中的字幕轨，不会隐式转写语音；需要语音识别时请使用 `transcribe` 或 `pipeline`。

## 平台与依赖

SubBake 仅支持 Linux，桌面端支持 Wayland 和 X11，详见[兼容性说明](docs/compatibility.md)。

- **FFmpeg**：媒体字幕轨处理与语音转写必需。
- **bubblewrap**：终端 Agent 的命令沙箱需要。
- **Tesseract**：位图字幕（PGS、VobSub、DVB）OCR 需要。
- **uv、Python 3 与 Qwen3-ASR 模型**：本地语音转写需要。

各依赖的安装命令见[外部依赖说明](docs/quick-start.md#外部依赖)。

## 安装

### Linux x64 预编译 CLI

[Releases](https://github.com/heyifan142857/subbake-rust/releases) 提供 GNU 预编译包，要求 glibc 2.35 或更新版本。下载压缩包和 `SHA256SUMS` 后执行：

```bash
sha256sum --check --ignore-missing SHA256SUMS
tar -xzf subbake-*-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 subbake-*-x86_64-unknown-linux-gnu/sbake "$HOME/.local/bin/sbake"
sbake --version
```

### 从源码安装 CLI

源码构建需要 Rust 1.88 或更新版本：

```bash
git clone https://github.com/heyifan142857/subbake-rust.git
cd subbake-rust
cargo install --path crates/subbake-cli
# 不需要交互式终端 Agent 时：
# cargo install --path crates/subbake-cli --no-default-features
```

### 安装或构建桌面端 Studio

桌面端可使用 `scripts/package/studio.sh` 构建 DEB 和 RPM 安装包，也可以直接从 Cargo 运行或安装。系统开发依赖、构建命令和打包步骤见[桌面端构建与打包](docs/desktop.md#build-and-run)。

## 快速开始

配置示例、CLI 常用命令、本地语音模型安装、转写流水线和桌面端快捷键已统一整理到 **[快速上手（中文）](docs/quick-start.md)**：

- 首次配置模型服务与 API 密钥：[配置模型服务](docs/quick-start.md#配置模型服务)
- 翻译、批量、转写与质检命令：[CLI 操作示例](docs/quick-start.md#cli-操作示例)
- 桌面端运行与剧集导入流程：[桌面端操作示例](docs/quick-start.md#桌面端操作示例)

完整参数请运行 `sbake --help` 或 `sbake <COMMAND> --help`。

## 文档导航

- [快速上手（中文）](docs/quick-start.md)：配置与常用操作示例
- [CLI 使用文档](docs/usage.md)：安装依赖、完整配置、全部命令与故障排查
- [桌面端 Studio 文档](docs/desktop.md)：构建打包、界面操作、快捷键、Agent 与设置
- [兼容性说明](docs/compatibility.md)：平台范围、配置版本和持久化数据兼容策略
- [本地推理实验记录](docs/local-models.md)：本地模型基准与推理验证记录
- [Agent 评估](docs/agent-evaluation.md) 与 [字幕/转写评估](docs/subtitle-evaluation.md)
- [更新记录](CHANGELOG.md)

## 许可证

[GNU General Public License v3.0](LICENSE)（GPL-3.0-only）
