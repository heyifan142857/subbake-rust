"""Offline audit of SubBake's Night Shift runs. No network or third-party packages."""
import argparse
import json
import re
from statistics import median
from collections import Counter
from decimal import Decimal
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAMES = {
    "Mara": ("玛拉", "马拉", "玛菈", "玛娜", "玛勒", "Mara"),
    "Felix": ("菲利克斯", "费利克斯", "菲力克斯", "费力克斯", "菲利斯", "Felix"),
    "Nora": ("诺拉", "诺娜", "娜拉", "诺菈", "Nora"),
}
MODES = ("economy", "turbo", "cinema")


def cues(path):
    rows = {}
    for pos, block in enumerate(re.split(r"\n\s*\n", path.read_text(encoding="utf-8-sig").strip()), 1):
        parts = block.split("\n", 2)
        rows[pos] = tuple(parts + [""] * (3 - len(parts)))
    return rows


def audit(source, output):
    bad, unresolved = [], []
    forms = {name: Counter() for name in NAMES}
    for i in sorted(source.keys() | output.keys()):
        a, b = source.get(i), output.get(i)
        if a is None or b is None or a[:2] != b[:2] or not b[2].strip() or (
            re.findall(r"<[^>]+>", a[2]) != re.findall(r"<[^>]+>", b[2])
        ):
            bad.append(i)
        if a is None:
            continue
        for name, variants in NAMES.items():
            if re.search(rf"\b{name}\b", a[2]):
                hits = [v for v in variants if b and v in b[2]]
                if len(hits) == 1:
                    forms[name][hits[0]] += 1
                else:
                    unresolved.append((i, name))
    inconsistent = sum(sum(c.values()) - max(c.values(), default=0) for c in forms.values())
    return dict(format_failures=bad, names=forms, inconsistent=inconsistent, unresolved=unresolved)


def fee(usage, peak):
    # DeepSeek Flash CNY per million tokens, 2026-12-28. Input includes cache hits.
    hits = usage["cached_input_tokens"]
    misses = usage["input_tokens"] - hits
    if min(misses, hits, usage["output_tokens"]) < 0:
        raise ValueError("Invalid usage")
    amount = Decimal("0.02") * hits + misses + 4 * usage["output_tokens"]
    return amount * (2 if peak else 1) / 1_000_000


def measure(folder, mode, source, peak):
    root = folder / mode
    data = json.loads((root / "metrics.json").read_text())
    if not data["success"] or data["model"] != "deepseek-flash" or data["mode"] != mode:
        raise ValueError(f"Invalid run: {root}")
    u = data["usage"]
    checks = audit(source, cues(root / "output.srt"))
    retained = sum(checks["names"][name][name] for name in NAMES)
    return {
        "字幕条数": len(source),
        "总耗时（秒）": Decimal(data["elapsed_ms"]) / 1000,
        "API 请求次数": u["requests"],
        "Input Tokens": u["input_tokens"],
        "其中缓存命中": u["cached_input_tokens"],
        "Output Tokens": u["output_tokens"],
        "按用量核算（元）": fee(u, peak),
        "格式校验失败数": len(checks["format_failures"]),
        "人名不一致次数": checks["inconsistent"],
        "人名未匹配次数": len(checks["unresolved"]),
        "保留英文人名次数": retained,
        "模型审校条数": data["reviewed"],
    }


def report(folder, peak):
    source = cues(HERE / "night-shift.srt")
    rounds = sorted(folder.glob("round[0-9]*"))
    if not rounds or len(source) != 108:
        raise ValueError("Expected round directories and 108 source cues")
    runs = {mode: [measure(r, mode, source, peak) for r in rounds] for mode in MODES}
    print("## 每项指标的单轮中位数\n")
    print("| 指标 | Economy | Turbo | Cinema |\n|---|---:|---:|---:|")
    keys = list(runs["economy"][0])
    for k in keys:
        values = [median(row[k] for row in runs[mode]) for mode in MODES]
        print("|", k, "|", " | ".join(map(str, values)), "|")
    print("\n## 逐轮明细\n")
    print("| 轮次 | 模式 |", " | ".join(keys[1:]), "|")
    print("|---|---|" + "---:|" * (len(keys)-1))
    for index, run in enumerate(rounds):
        for mode in MODES:
            row = runs[mode][index]
            print("|", run.name, "|", mode, "|", " | ".join(str(row[k]) for k in keys[1:]), "|")
    total = sum(row["按用量核算（元）"] for rows in runs.values() for row in rows)
    print(f"\n按 DeepSeek Flash 人民币{'高峰' if peak else '空闲'}价，合计 {total} 元。")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", nargs="?", type=Path, default=HERE / "results")
    parser.add_argument("--off-peak", action="store_true")
    args = parser.parse_args()
    report(args.folder, not args.off_peak)
