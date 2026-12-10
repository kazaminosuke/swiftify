# device-check

Plays two generated FLAC click tracks (128 and 90 BPM) in a Swiftify binary on
this machine's GPU and PipeWire, without the user's profile, account,
desktop or speakers:

- a fresh profile (`Swiftify.ini`) whose saved local queue holds the two
  tracks, so playback starts from MPRIS without input
- a headless cage on a GPU render node through Mesa EGL
  (`SWIFTIFY_CHECK_RENDER_NODE`, `/dev/dri/renderD128` by default), started
  with `--immersive`
- audio into a temporary PipeWire null sink, recorded from its monitor. The
  stream is pinned to the sink with `PIPEWIRE_ALSA` `target.object`; if it
  shows up anywhere else, the check pauses at once and stops
- a private D-Bus session, for MPRIS

```sh
tools/device-check/run.sh BUILD/swiftify OUT_DIR
```

`OUT_DIR` receives two screenshots, at 5 s (`immersive-5.png`) and 25 s
(`immersive-25.png`). It also receives the MPRIS readings, memory, CPU and GPU
use while playing (`session.log`), and the recording (`capture.raw`, s16le
48 kHz stereo). `capture.txt` is its summary:
how long sound lasted, the click count and interval, which gives the tempo,
and how many silent 10 ms windows fell inside it. The default sink, the
user's settings and the session bus are left as they were. The null sink is
removed afterwards.

Needs `cage`, `grim`, `ffmpeg`, `pactl`, `parec`, `busctl`, `dbus-run-session`
and Python 3.
