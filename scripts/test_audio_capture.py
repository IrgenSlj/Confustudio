import contextlib
from array import array
import io
import json
import math
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch
import wave


detector = runpy.run_path(str(Path(__file__).with_name("check-audio-capture.py")))


def write_capture(path, rate, gaps=(), pilot_channel=1):
    samples = array("h")
    for frame in range(rate * 2):
        time = frame / rate
        pilot = 3800 * math.sin(2 * math.pi * 3000 * time + 0.3)
        if any(start <= frame < end for start, end in gaps):
            pilot = 0
        other = 2000 * math.sin(2 * math.pi * 330 * time)
        pair = (other, pilot) if pilot_channel == 1 else (pilot, other)
        samples.extend(round(value) for value in pair)
    if sys.byteorder == "big":
        samples.byteswap()
    with wave.open(str(path), "wb") as target:
        target.setparams((2, 2, rate, 0, "NONE", "not compressed"))
        target.writeframes(samples.tobytes())


class CaptureTest(unittest.TestCase):
    def test_detects_one_render_quantum_at_arbitrary_alignment(self):
        for rate in (44100, 48000, 96000):
            with self.subTest(rate=rate), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "drop.wav"
                first = rate + 13
                # The playback device can run at 48 kHz on a different clock.
                length = round(rate * 128 / 48000)
                write_capture(path, rate, [(first, first + length)])
                output = io.StringIO()
                with patch.object(sys, "argv", ["check-audio-capture.py", str(path)]), contextlib.redirect_stdout(output):
                    self.assertEqual(detector["main"](), 1)
                report = json.loads(output.getvalue())
                gap, = report["candidateGaps"]
                self.assertLessEqual(abs(gap["startSeconds"] * rate - first), round(rate / 1000))
                self.assertLessEqual(abs(gap["endSeconds"] * rate - first - length), round(rate / 1000))

    def test_respects_range_and_requires_the_pilot_on_the_right(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "capture.wav"
            write_capture(path, 48000, [(0, 1000), (95000, 96000)])
            with wave.open(str(path)) as capture:
                self.assertEqual(detector["inspect"](capture, 0.1, 1.9)["candidateGaps"], [])
            write_capture(path, 48000, pilot_channel=0)
            with wave.open(str(path)) as capture, self.assertRaisesRegex(ValueError, "no clean 3 kHz pilot"):
                detector["inspect"](capture, 0, None)


if __name__ == "__main__":
    unittest.main()
