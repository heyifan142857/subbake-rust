# Night Shift 英译中性能基准

测试对象是 SubBake 的 Rust 文件翻译入口 `translate_subtitle`。三个模式使用同一模型、同一输入和各自的默认翻译策略，比较交付一份完整 SRT 的耗时、资源消耗和结构可靠性。结果见[逐轮报告](REPORT.md)，原始译文和用量见 [results](results/)。

## 语料与运行环境

- [Night Shift](night-shift.srt) 是为本项目编写的原创虚构广播剧，按仓库 LICENSE 随项目分发。6 个场景、108 条英文字幕、23 处姓名、斜体及多行对白。没有使用商业影片台词或用户文件。
- 2026-12-28 北京时间 17 点时段，Fedora Linux 45，Intel Core i9-13900HX，Rust 1.100.0，SubBake 基线 `5deb514`，Cargo dev 构建，使用仓库锁文件。
- 官方 DeepSeek API，OpenAI Chat 协议，`deepseek-flash`。模型别名可能随时间更新。本次使用英文到简体中文的单语输出。只从本地配置载入后端，模式、存储、语种和预算均由示例指定。
- 每轮以全新临时目录隔离请求缓存、术语表、翻译记忆及断点。服务端前缀缓存仍生效，表中单列命中量。三轮顺序为 E/T/C、T/C/E、C/E/T。各轮串行，同一模式内部使用项目默认并发策略。
- 单次最多 30 次模型请求、120,000 Token 软预算、常规重试 1 次。计时从进入翻译函数至返回，包含解析、模型等待、审校、校验和写文件，排除编译、生成输入和余额查询。请求数和 Token 来自 SubBake 收集的模型响应 usage，不含余额查询。

## 指标口径

- 每项取三轮的中位数，各列指标可能来自不同轮次。逐轮明细保留异常值。3 次试验的耗时受网络和服务负载影响，不能推断长片吞吐或生产环境的尾延迟。
- 格式失败按最终交付的字幕条目计数。逐位置检查序号、起止时间、非空文本和标签序列，缺失或多出也计错，同一条只计一次。允许中文重新断行。此指标无法统计模型首稿曾经出错又被修复的次数。
- 逐条从英文提取 Mara（7 处）、Felix（8 处）、Nora（8 处）。每轮、每人独立取出现最多的译法，其他已识别写法按出现次数计不一致。第 78 条的两个人名分别计分。未识别或匹配多种形式单列为未匹配。英文原名也算一种写法，另列保留次数。词表见 [report.py](report.py)。这些检查不衡量语义准确性或自然度。
- [官方人民币价目](https://api-docs.deepseek.com/zh-cn/quick_start/pricing/)在测试时段的每百万 Token 单价为缓存命中 0.04 元、未命中 2 元、输出 8 元。费用按 `(命中 × 0.04 + (输入 − 命中) × 2 + 输出 × 8) / 1,000,000` 核算。按每次实际用量计算后再取中位数。复测前请核对价格和时段。
- [余额接口](https://api-docs.deepseek.com/api/get-user-balance/)只能反映账户级余额。原始记录的 `balance_delta` 为开始前与结束后两秒的余额差。零差额不能证明免费，非零差额也可能包含其他任务的扣款。费用表不将差额当作逐请求账单。

## 复现

在仓库根目录执行离线检查和汇总，需 Python 3.10+。

```sh
python3 -B -m unittest discover -s benchmarks/dialogue
python3 benchmarks/dialogue/report.py
```

以下命令会产生实际 API 费用。需要已配置的官方 DeepSeek Flash profile 和单币种账户，凭据由 SubBake 原有配置机制解析。脚本要求新目录，避免覆盖已发布的记录。脚本不会把 API 密钥和账户余额写入结果。

```sh
benchmarks/dialogue/run.sh --live ~/.config/subbake/config.toml deepseek-flash /tmp/subbake-run
python3 benchmarks/dialogue/report.py /tmp/subbake-run
```

整轮在空闲时段完成时，汇总命令加 `--off-peak`。跨计费时段需分开核算。
