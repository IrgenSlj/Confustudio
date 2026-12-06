# Tape magnetization bench

Run from the repo root.

```sh
cargo run --release --locked -p confu-render --example tape_lab
```

The example writes float WAVs under `target/tape-lab/`. It renders the same
drum pattern and bass tone through the aligned dry path, a soft clip, and
two widths of a normalized Jiles–Atherton hysteresis stage. The integrator
uses RK4 on linear field segments at 4× with the existing half-band filters.
The lab varies loop width with fixed reversible fraction and coupling.
This isolates magnetization so AC bias, record/play head coloration and
flutter do not influence the choice. [Chowdhury, DAFx 2019](https://dafx.de/paper-archive/2019/DAFx2019_paper_3.pdf)

## Initial results at 48 kHz

All program renders are matched to −17.26 dBFS RMS. The 128-frame stereo
p95 is a native ARM64 release benchmark of the prototype. The overload
probe is a 307 Hz sine at +6.02 dBFS into 8× input drive, before output trim.

| Model | Program peak | Overload peak | Stereo p95 | 7013 Hz alias + noise at 1× / 4× | 9973 Hz alias + noise at 1× / 4× |
| --- | ---: | ---: | ---: | ---: | ---: |
| Soft clip | −8.47 dBFS | +0.57 dBFS | 29 µs | −38.0 / −116.0 dB | −20.0 / −113.8 dB |
| Narrow loop | −8.39 dBFS | −0.44 dBFS | 138 µs | −12.6 / −75.2 dB | −10.7 / −63.7 dB |
| Wide loop | −7.02 dBFS | −0.49 dBFS | 151 µs | −15.0 / −69.4 dB | −12.5 / −63.6 dB |

Alias plus noise excludes in-band harmonics, DC and the fundamental. The wide
loop crosses zero field at −0.134 and +0.134 normalized magnetization. The
10 ms aligned bypass fades settle to exactly the dry path and had a maximum
adjacent sample difference of 0.002 during the tested transitions. The dry
signal is continuously oversampled in this bench, which makes the timing
comparison reproducible. The production footswitch path still needs its own
phase, transient and CPU checks.

## Voicing decision

Keep the narrow loop and soft clip for the first blind comparison. The wide
loop used more CPU, had higher matched peaks, and had no alias advantage at
the test frequencies. Listen to the matched WAVs on bass, percussion and a
full mix before choosing the stock control ranges. Verify true peaks and
mobile WASM render cost with the actual pedal and bypass path. Use the
prototype measurements as baselines for that comparison.
