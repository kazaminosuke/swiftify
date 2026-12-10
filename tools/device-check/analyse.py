# SPDX-License-Identifier: GPL-3.0-or-later
"""analyse.py CAPTURE.raw: s16le 48 kHz stereo. Reports how long sound was
present, the click interval (tempo) and any gap inside the sounding part."""
import array, sys
raw = array.array("h", open(sys.argv[1], "rb").read())
left = raw[::2]
rate = 48000
window = rate // 100
levels = []
for start in range(0, len(left) - window, window):
    block = left[start:start + window]
    levels.append(max(abs(min(block)), abs(max(block))) / 32768)
peak = max(levels) or 1
# levels relative to the loudest window, since the stream volume and the
# player's volume curve set the absolute level
levels = [v / peak for v in levels]
sounding = [i for i, v in enumerate(levels) if v > 0.05]
if not sounding:
    sys.exit("no sound recorded")
first, last = sounding[0], sounding[-1]
gaps = [i for i in range(first, last) if levels[i] <= 0.05]
onsets = [i for i in range(first + 1, last) if levels[i] > 0.6 and levels[i - 1] <= 0.6]
intervals = [b - a for a, b in zip(onsets, onsets[1:])]
intervals.sort()
median = intervals[len(intervals) // 2] if intervals else 0
print(f"recorded {len(left) / rate:.1f}s, sound from {first / 100:.2f}s to {last / 100:.2f}s "
      f"({(last - first) / 100:.1f}s), peak {peak:.3f} ({20 * __import__("math").log10(peak):.1f} dBFS)")
print(f"clicks {len(onsets)}, median interval {median * 10} ms"
      + (f" = {6000 / median:.1f} BPM" if median else ""))
print(f"silent 10 ms windows inside the sounding part: {len(gaps)}")
