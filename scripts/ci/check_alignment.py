"""Run the optional offline timing consistency check with PocketSphinx goforward.raw."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import wave


def stamp(ms):
    seconds, fraction = divmod(ms, 1000)
    minutes, seconds = divmod(seconds, 60)
    return f"00:{minutes:02}:{seconds:02},{fraction:03}"


def measure(binary, base, pcm, cues):
    with wave.open(str(base.with_suffix(".wav")), "wb") as audio:
        audio.setparams((1, 2, 16000, 0, "NONE", ""))
        audio.writeframes(pcm)
    subtitle = base.with_suffix(".srt")
    subtitle.write_text("\n".join(
        f"{number}\n{stamp(start)} --> {stamp(end)}\n{text}\n"
        for number, (start, end, text) in enumerate(cues, 1)
    ), encoding="utf-8")
    data = subprocess.check_output([
        binary, "align", subtitle, "--media", base.with_suffix(".wav"),
        "--mode", "forced", "--language", "en", "--device", "cpu",
        "--dry-run", "--json",
    ], env=dict(os.environ, HF_HUB_OFFLINE="1"))
    result = json.loads(data)
    if result["report"]["accepted"] != len(cues):
        raise RuntimeError(f"{base.name} requires review")
    return result["preview"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("recording", type=Path)
    parser.add_argument("--binary", default="target/release/sbake")
    args = parser.parse_args()
    raw = args.recording.read_bytes()
    if hashlib.sha256(raw).hexdigest() != "f15c60ec54059d8b66e410d0064945a0b0a04ea56e1ddca1958e493c0cf70e71":
        parser.error("Expected the 16 kHz goforward.raw fixture")
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        cues = [(20, 1000, "Go forward"), (1010, 2500, "ten meters.")]
        baseline = measure(args.binary, root / "base", raw, cues)
        delayed = measure(args.binary, root / "delayed", bytes(400 * 32) + raw, cues)
        track = bytearray()
        repeated = []
        for i in range(18):
            t = len(track) // 32
            repeated.append((t + 200, t + 1900, "Go forward ten meters."))
            track.extend(raw.ljust(32 * (3000 + 250 * (i % 4)), b"\0"))
        series = measure(args.binary, root / "series", track, repeated)
    words = [w["timing"] for group in baseline["words"] for w in group]
    late = [w["timing"] for group in delayed["words"] for w in group]
    if len(words) != 4 or len(late) != 4:
        raise RuntimeError("Unexpected word count")
    shifts = [b["start_ms"] - a["start_ms"] for a, b in zip(words, late)]
    errors = [
        max(abs(row["aligned"][key] - (cue[0] - 200) - reference[key])
            for row, cue in zip(series["changes"], repeated, strict=True))
        for key, reference in (("start_ms", words[0]), ("end_ms", words[-1]))
    ]
    print(json.dumps(dict(words=words, shifted_by_ms=shifts, max_boundary_errors_ms=errors)))
    if max(abs(s - 400) for s in shifts) > 120 or max(errors) > 150:
        raise SystemExit("Timing consistency regression")


if __name__ == "__main__":
    main()
