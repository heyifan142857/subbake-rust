"""SubBake local ASR protocol v1. stdout is reserved for JSON Lines."""
import json
import re
import os
import sys

reply = sys.stdout
sys.stdout = sys.stderr
import numpy as np
import soundfile as sf
import torch
from qwen_asr import Qwen3ASRModel, Qwen3ForcedAligner

names = dict(zip("zh en yue ar de fr es pt id it ko ru th vi ja tr hi ms nl sv da fi pl cs fil fa el ro hu mk".split(),
                 "Chinese English Cantonese Arabic German French Spanish Portuguese Indonesian Italian Korean Russian Thai Vietnamese Japanese Turkish Hindi Malay Dutch Swedish Danish Finnish Polish Czech Filipino Persian Greek Romanian Hungarian Macedonian".split()))
codes = {v: k for k, v in names.items()}
aligned = set("zh yue en de es fr it pt ru ko ja".split())
torch.set_num_threads(min(6, os.cpu_count() or 1))


def span(start, end):
    return dict(start_ms=round(start * 1000), end_ms=round(end * 1000))


def utterances(audio, rate):
    """Cut long quiet gaps before alignment. Keep short pauses in context."""
    frame = rate // 50
    full = len(audio) // frame
    if full == 0:
        return [(0, len(audio))]
    peaks = np.max(np.abs(audio[:full*frame].reshape(full, frame)), axis=1)
    voiced = np.flatnonzero(peaks > 0.003)
    cuts = [0]
    for i in np.flatnonzero(np.diff(voiced) >= 75):
        cut = int(voiced[i] + voiced[i+1] + 1) * frame // 2
        if cut - cuts[-1] >= 2*rate and len(audio) - cut >= 2*rate:
            cuts.append(cut)
    return list(zip(cuts, cuts[1:] + [len(audio)]))


def recognize(model, req, precise):
    audio, rate = sf.read(req["audio"], dtype="float32")
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    lo, hi = req["core_ms"]
    start_sample = lo * rate // 1000
    end_sample = hi * rate // 1000 if hi else len(audio)
    lang = req["language"]
    forced = None if lang == "auto" else names[lang]
    if precise and not forced:
        detected = model.transcribe(audio=(audio[:rate*12], rate))[0].language
        lang = codes.get(detected, "auto")
    segments = []
    if precise and lang in aligned:
        intervals = utterances(audio, rate)
        results = model.transcribe(audio=[(audio[a:b], rate) for a,b in intervals],
                                   language=names[lang], return_time_stamps=True)
        for (a, b), result in zip(intervals, results, strict=True):
            clip = audio[a:b]
            offset = a / rate
            words = result.time_stamps.items if result.time_stamps else []
            text = result.text
            if text.strip() and not words:
                raise ValueError("alignment")
            offsets = []
            pos = 0
            for word in words:
                start = text.casefold().find(word.text.casefold(), pos)
                if start < 0:
                    raise ValueError("alignment")
                offsets.append(start if offsets else 0)
                pos = start + len(word.text)
            offsets.append(len(text))
            # A forced alignment can extend a short function word across a long
            # pause. Clip only sustained, near-silent margins inside its span.
            spans = []
            for word in words:
                start, end = word.start_time, word.end_time
                if end - start > 0.8:
                    part = clip[round(start*rate):round(end*rate)]
                    voiced = np.flatnonzero(np.abs(part) > 0.003)
                    if len(voiced):
                        if voiced[-1] < len(part) - rate*0.5:
                            end = start + (voiced[-1].item()+1)/rate + 0.04
                        if voiced[0] > rate*0.5:
                            start += voiced[0].item()/rate - 0.04
                spans.append((start + offset, end + offset))
            # Separate word ownership from chunk edges before Rust segmentation.
            tokens = []
            for i, (start, end) in enumerate(spans):
                tokens.append(dict(text=text[offsets[i]:offsets[i+1]], timing=span(start, end)))
                boundary = i+1 == len(words)
                if not boundary:
                    following_start, following_end = spans[i+1]
                    midpoint = (start + end) * 500
                    next_midpoint = (following_start + following_end) * 500
                    boundary = any(midpoint < cut <= next_midpoint for cut in (lo, hi))
                    boundary |= following_start - end >= 0.7
                if boundary or end - tokens[0]["timing"]["start_ms"]/1000 >= 5:
                    segments.append(dict(text="".join(t["text"] for t in tokens), tokens=tokens,
                                         timing=dict(start_ms=tokens[0]["timing"]["start_ms"], end_ms=tokens[-1]["timing"]["end_ms"])))
                    tokens = []
    else:
        for i in range(start_sample, end_sample, rate*6):
            part = audio[i:min(i+rate*6, end_sample)]
            r = model.transcribe(audio=(part, rate), language=forced)[0]
            if r.text.strip():
                lang = codes.get(r.language, lang)
                segments.append(dict(text=r.text, timing=span(i/rate, (i+len(part))/rate), tokens=[]))
    return dict(language=lang, segments=segments)


def align_existing(model, req):
    lang = names[req["language"]]
    with sf.SoundFile(req["audio"]) as source:
        rate = source.samplerate
        start, end = req["core_ms"]
        source.seek(min(len(source), start * rate // 1000))
        audio = source.read((end - start) * rate // 1000, dtype="float32")
    texts = [re.sub(r"\{[^}]*\}|<[^>]*>|\\[Nnh]", " ", t) for t in req["texts"]]
    words = [model.aligner_processor.encode_timestamp(t, lang)[0] for t in texts]
    segments = []
    if len(audio) and any(words):
        result = model.align(audio=(audio, rate), text=" ".join(texts), language=lang)[0]
        # Refuse to shift subsequent cue boundaries if tokenization changed.
        if [item.text for item in result.items] != [w for group in words for w in group]:
            return dict(language=req["language"], segments=[])
        cursor = 0
        for group, text in zip(words, texts):
            items = result.items[cursor:cursor+len(group)]
            cursor += len(group)
            tokens = [dict(text=w.text, timing=span(w.start_time, w.end_time)) for w in items]
            timing = span(items[0].start_time, items[-1].end_time) if items else span(0, 0)
            segments.append(dict(text=text, timing=timing, tokens=tokens))
    return dict(language=req["language"], segments=segments)


def run():
    model = None
    for line in sys.stdin:
        try:
            req = json.loads(line)
            if req["version"] != 1:
                raise ValueError("protocol")
            if req["op"] == "shutdown":
                return
            if model is None:
                device = req["device"]
                if device == "auto":
                    device = "cuda" if torch.cuda.is_available() else "cpu"
                if device == "cuda" and not torch.cuda.is_available():
                    raise ValueError("CUDA unavailable")
                # Keep the larger CPU model and aligner within laptop memory budgets.
                cpu_dtype = torch.bfloat16 if req["model"].endswith("Qwen3-ASR-1.7B") else torch.float32
                kwargs = dict(dtype=cpu_dtype if device == "cpu" else torch.float16, device_map=device)
                align = req.get("aligner")
                if req["op"] == "align":
                    model = Qwen3ForcedAligner.from_pretrained(req["model"], **kwargs)
                else:
                    model = Qwen3ASRModel.from_pretrained(req["model"], **kwargs, max_new_tokens=2048, max_inference_batch_size=2,
                        forced_aligner=align, forced_aligner_kwargs=kwargs if align else None)
            response = dict(result=align_existing(model, req) if req["op"] == "align"
                            else recognize(model, req, bool(align)))
        except Exception as exc:
            response = dict(error=str(exc) if str(exc) in ("CUDA unavailable", "alignment") else type(exc).__name__)
        print(json.dumps(dict(version=1, **response)), file=reply, flush=True)


run()
