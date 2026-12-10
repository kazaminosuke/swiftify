# SPDX-License-Identifier: GPL-3.0-or-later
"""profile.py MUSIC_DIR CONF: writes a Swiftify settings file whose saved
local queue is the two click tracks, the first one current at 0:00."""
import json, sys
from pathlib import Path
from urllib.parse import quote
music, conf = Path(sys.argv[1]), Path(sys.argv[2])
songs = []
for bpm in (128, 90):
    songs.append({"name": f"Click {bpm}", "artists": "Swiftify Check", "albumName": "Device Check",
                  "uri": "file://" + quote(str(music / f"click-{bpm}.flac")), "isExplicit": False,
                  "durationMs": 75000})
state = {"version": 1, "queue": songs, "currentIndex": 0, "shuffledOrder": [0, 1], "history": [],
         "positionMs": 0, "durationMs": 75000, "shuffle": False, "repeat": 0}
text = json.dumps(state, separators=(",", ":")).replace("\\", "\\\\").replace('"', '\\"')
conf.write_text("[General]\n"
                f'localPlaybackStateV1="{text}"\n'
                f'youtubePlaybackStateV1="{text}"\n'
                "language=ja\n")
