<div align="center">
  <img src="crates/subbake-desktop/assets/subbake.svg" width="104" alt="SubBake" />
  <h1>SubBake</h1>
  <p>在 Linux 上提取、转写、翻译和校对影视字幕。</p>
  <p><a href="docs/quick-start.md">快速上手</a> · <a href="#如何选择翻译模式">翻译模式</a> · <a href="#字幕翻译性能实测">性能实测</a> · <a href="https://github.com/heyifan142857/subbake-rust/releases">下载 CLI</a></p>
</div>

SubBake 起源于我看电影时的一个需求：找不到合适的中文字幕时，能不能自己翻译整部电影，还能逐句对照原文、修正译名？处理整季剧集时，还可以使用批量队列、断点续跑和人物档案。

![SubBake Studio 深色界面，按时间轴并排显示 Night Shift 的英文原文和简体中文译文](docs/images/studio.png)

*Studio 打开仓库中的原创短片字幕 [Night Shift](benchmarks/dialogue/night-shift.srt)，右侧是 [Turbo 第一轮实测译文](benchmarks/dialogue/results/round1/turbo/output.srt)。*

## 从影片到双语字幕

- **校准字幕时间轴**　在桌面端或终端工作台按 `F7`，或运行 `sbake align episode.srt --media episode.mkv --dry-run`。支持整体平移、自动同步、参考字幕匹配和本地 Qwen 强制对齐。[查看操作说明与实测结果](docs/alignment.md)
- **已有字幕文件**　直接翻译 SRT、VTT、ASS/SSA、TTML/DFXP 或 TXT。支持逐句对照、离线质检和润色差异预览。
- **视频带内嵌字幕**　通过 FFmpeg 提取字幕轨。遇到 PGS、VobSub 等位图字幕时，用 Tesseract 识别文字。
- **只有音轨**　用本地 Qwen3-ASR 转写语音，再翻译生成的字幕。也可以只转写，保留原语言。
- **处理整季剧集**　在 Studio 中打开剧集目录，选择要处理的集数。任务中断后可从已保存的进度继续。

> 目前为预览版，命令和配置可能调整。建议保留原片及原始字幕，先用短片段试跑。

## 如何选择翻译模式

| 模式 | 什么时候选 | 如何处理字幕 |
| --- | --- | --- |
| `economy` | 批量处理，优先控制用量 | 合并为大批次，对重复台词去重，减少模型调用 |
| `turbo`（默认） | 日常观影，兼顾速度与上下文 | 自适应调整并发数，参考相邻台词和已确认译文，校对人名 |
| `cinema` | 对对白语境、称呼和术语有较高要求 | 按场景安排翻译，预检术语，跨场景核对重复台词并逐条审校 |

### 并发翻译时，怎样让角色称呼保持一致？

多个批次同时发出时，上一批译文可能还没返回。SubBake 可以用人物档案记录角色的原名、译名、别名、人物关系、说话风格和称呼。构建请求时，程序根据说话人和片段中出现的名称挑选相关档案，减少无关上下文占用的 Token。

人物档案能给模型提供参考，但无法保证译名始终一致。下面的测试分别统计了译名变化和英文原名保留情况。

### 中途停止后，哪些结果能继续用？

程序按批次保存进度。恢复时会检查输入文件和翻译配置的指纹，避免把旧译文套到已修改的字幕上。双语顺序、字号等排版选项单独记录。输出前再检查片段 ID、时间轴和格式标记。

## 字幕翻译性能实测

在约 112 分钟的英文电影上，Turbo 用了约 45 秒，106 处人名中有 4 处偏离片内常用译法。Cinema 用了约 5 分 36 秒，未发现这类偏差，但消耗了更多 Token。下表是单片单次运行结果，费用按用量估算。

| 模式 | 总耗时 | 有用量记录的请求 | 估算费用 | 人名不一致 |
| --- | ---: | ---: | ---: | ---: |
| Economy | 41.4 秒 | 8 | ¥0.15 | 13 / 106 |
| Turbo | 44.5 秒 | 12 | ¥0.17 | 4 / 106 |
| Cinema | 335.9 秒 | 494 | ¥1.88 | 0 / 106 |

短片上的表现有所不同。对 108 条公开字幕各跑三轮，Cinema 有两轮保留了全部英文人名。译名一致并不代表翻译准确。可查看[复现步骤](benchmarks/dialogue/README.md)和[逐轮结果](benchmarks/dialogue/REPORT.md)。

<details>
<summary>展开完整数据、计费口径与测试限制</summary>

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

</details>

## 试用命令

[安装 CLI](#安装) 后，在仓库根目录运行离线质检，无需配置模型。

```bash
sbake qa benchmarks/dialogue/night-shift.srt
```

[配置模型服务](docs/quick-start.md#配置模型服务) 后，可以翻译单个文件或批量处理目录。使用付费 API 会产生费用。

```bash
sbake translate episode.srt --target-lang Chinese --mode turbo
sbake batch ./subtitles --target-lang Chinese
```

## 使用入口

| 入口 | 命令 | 适合场景 | 详细文档 |
| --- | --- | --- | --- |
| 命令行 CLI | `sbake <COMMAND>` | 单文件/批量处理、脚本与自动化 | [CLI 使用文档](docs/usage.md) |
| 全屏 TUI | `sbake tui [文件或目录]` | 字幕对照、质检、剧集队列与 Agent 审批 | [终端工作台](docs/terminal-studio.md) |
| 终端 Agent | `sbake` 或 `sbake agent` | 对话式交互、计划审批、会话恢复与撤销 | [终端 Agent](docs/usage.md#interactive-agent) |
| 桌面端 Studio | `sbake-gui` | 字幕预览与校对、剧集队列、模型与 Agent 管理 | [桌面端文档](docs/desktop.md) |

`sbake translate movie.srt --tui` 和 `sbake batch ./season --tui` 可以单独显示实时进度。脚本和 JSON 输出请省略 `--tui`。

`translate` 只处理字幕、文本文件或媒体中的字幕轨，不会隐式转写语音；需要语音识别时请使用 `transcribe` 或 `pipeline`。

## Rust 工作区

| 模块 | 职责 |
| --- | --- |
| [subbake-core](crates/subbake-core) | 字幕片段、人物与术语上下文、进度状态和输出校验 |
| [subbake-app](crates/subbake-app) | 组织应用层用例，供不同入口调用 |
| [subbake-adapters](crates/subbake-adapters) | 接入模型服务、文件存储与媒体工具 |
| [subbake-runtime](crates/subbake-runtime) | 桌面端与终端共享的文档、进度、队列调度和 Agent 会话执行 |
| [subbake-tui](crates/subbake-tui) | 终端 Agent 与全屏工作台 |
| [subbake-agent](crates/subbake-agent) | 交互式任务规划、操作确认、会话恢复与撤销 |
| [subbake-cli](crates/subbake-cli) / [subbake-desktop](crates/subbake-desktop) | 命令行入口与 GPUI 桌面界面 |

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
