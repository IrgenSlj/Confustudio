#!/usr/bin/env python3
"""Find missing worklet pilot tone in a stereo hardware capture."""

import argparse
from array import array
from itertools import chain
import json
import math
import statistics
import sys
import wave


PILOT_HZ = 3000


def windows(capture, frames, end, sine, cosine):
    channels = capture.getnchannels()
    while capture.tell() + frames <= end:
        # Read up to one second at a time, keeping long device runs bounded.
        count = min((end - capture.tell()) // frames, capture.getframerate() // frames)
        first = capture.tell()
        samples = array("h", capture.readframes(count * frames))
        if len(samples) != count * frames * channels:
            raise ValueError("truncated WAV capture")
        if sys.byteorder == "big":
            samples.byteswap()
        for offset in range(0, count * frames, frames):
            start = offset * channels + 1
            right = samples[start:start + frames * channels:channels]
            i = sum(sample * ref for sample, ref in zip(right, cosine))
            q = sum(sample * ref for sample, ref in zip(right, sine))
            rms = math.sqrt(sum(sample * sample for sample in right) / frames)
            yield first + offset, 2 * math.hypot(i, q) / frames, rms


def inspect(capture, start, end):
    if capture.getnchannels() != 2 or capture.getsampwidth() != 2:
        raise ValueError("use a stereo 16-bit PCM WAV capture with the pilot on the right")
    rate = capture.getframerate()
    if PILOT_HZ >= rate / 2:
        raise ValueError("pilot frequency must be below half the capture rate")
    first = round(start * rate)
    last = round(end * rate) if end is not None else capture.getnframes()
    if first < 0 or last > capture.getnframes() or last - first < rate:
        raise ValueError("analysis range must include at least one full second within the capture")
    capture.setpos(first)
    frames = round(rate / 1000)
    angles = [2 * math.pi * PILOT_HZ * i / rate for i in range(frames)]
    # Quadrature detection is independent of route delay and phase drift.
    measurements = windows(capture, frames, last, list(map(math.sin, angles)), list(map(math.cos, angles)))
    calibration = [next(measurements) for _ in range(rate // frames)]
    level = statistics.median(amplitude for _, amplitude, _ in calibration)
    total = statistics.median(rms for _, _, rms in calibration)
    if level < 32768 * 10 ** (-55 / 20) or level < 0.8 * math.sqrt(2) * total:
        raise ValueError("no clean 3 kHz pilot in the first second of the range; check the channel and level")
    threshold = level * 10 ** (-9 / 20)
    gaps = []
    gap_start = None
    for frame, amplitude, _ in chain(calibration, measurements):
        if amplitude < threshold:
            if gap_start is None:
                gap_start = frame
        elif gap_start is not None:
            gaps.append((gap_start, frame))
            gap_start = None
    measured_end = frame + frames
    if gap_start is not None:
        gaps.append((gap_start, measured_end))
    return {
        "captureRateHz": rate,
        "pilotFrequencyHz": PILOT_HZ,
        "pilotDbfsPeak": round(20 * math.log10(level / 32768), 2),
        "windowMs": round(1000 * frames / rate, 3),
        "analyzedSeconds": [first / rate, measured_end / rate],
        "candidateGaps": [
            {"startSeconds": a / rate, "endSeconds": b / rate, "durationMs": round(1000 * (b - a) / rate, 3)}
            for a, b in gaps
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wav", help="stereo 16-bit PCM WAV with the pilot on the right")
    parser.add_argument("--start", type=float, default=0, help="capture timestamp in seconds, starting on clean pilot")
    parser.add_argument("--end", type=float, help="capture timestamp in seconds, before the route is closed")
    args = parser.parse_args()
    try:
        if not math.isfinite(args.start) or (args.end is not None and not math.isfinite(args.end)):
            raise ValueError("use finite capture timestamps")
        with wave.open(args.wav, "rb") as capture:
            report = inspect(capture, args.start, args.end)
    except (OSError, EOFError, ValueError, wave.Error, StopIteration) as error:
        parser.error(str(error) or "capture ended during pilot calibration")
    print(json.dumps(report, indent=2))
    return int(bool(report["candidateGaps"]))


if __name__ == "__main__":
    sys.exit(main())
