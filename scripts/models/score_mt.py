"""Run the offline CLI quality checks on benchmark_mt.py JSON Lines output."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile


def timestamp(seconds):
    return f"00:{seconds // 60:02}:{seconds % 60:02},000"


def run(binary, results):
    rows = [json.loads(line) for line in Path(results).read_text().splitlines()]
    with tempfile.TemporaryDirectory() as tmp:
        for direction in range(3):
            cues = [row for row in rows if row["src"] == direction]
            if [row["id"] for row in cues] != list(range(100)):
                raise ValueError("Missing, duplicated or unordered cues")
            files = [Path(tmp) / f"{k}.srt" for k in ("text", "reference")]
            for path in files:
                with path.open("w") as file:
                    for i, row in enumerate(cues):
                        print(i+1, file=file)
                        print(timestamp(i*4), "-->", timestamp(i*4+3), file=file)
                        print(row[path.stem], "\n", sep="", file=file)
            for args in [("qa", files[0]), ("evaluate", *files)]:
                response = subprocess.check_output([binary, *args, "--json"])
                print(json.dumps(dict(direction=direction, report=json.loads(response))))


if __name__ == "__main__":
    run(*sys.argv[1:])
