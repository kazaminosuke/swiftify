# Synchronized lyrics

For a local recording, Swiftify first checks for lyrics kept with Lyrics Tools
for that file URL. It then looks in the same directory for an edited `.swiftify.ttml` sidecar, then a matching
`.lrc`, then a matching `.ttml`. For example, use `Track.lrc` alongside
`Track.flac`. Without any of those, lyrics among the file's own tags are used:
timed ones straight away, and plain ones when no other source has any.
The LRC parser accepts a UTF-8 BOM, multiple timestamps per
line and signed `[offset:]` metadata. Enhanced LRC and timed TTML can supply
word cues. Plain lyrics retain their untimed reading view.

Both lyric views let you scroll through the full text. Timed lyrics follow the
current line, pause following while you browse and resume after browsing or a seek.
Settings offers a karaoke sweep or whole-line highlighting. The sweep uses the
start and end of each timed glyph run and continues on the next wrapped row.
Cues with line timing remain highlighted by line. The local Qt path uses the native clock, including its
presentation estimate when the output backend can supply one. A lyric-line
seek uses the same timing correction as highlighting.

Timing corrections are saved per track in milliseconds. Positive values
display a lyric later. The controls adjust in 25 ms steps and reset the
current track to 0 ms. The track URI is hashed for storage. Moving a local
file to a different URI gives it a different correction. Tracks without a
per-track setting use the saved global delay.

Local timed-lyric edits are written to a separate `.swiftify.ttml` sidecar.
The original LRC or TTML file remains available alongside that sidecar. Regular
TTML resolves `begin`, `end` and `dur` relative to their parent, including clock,
frame and tick units. Apple Music's `itunes` profile and existing Swiftify edits
also support their authored absolute spans. A document with collapsed timings can
still be read as plain text. A backing vocal marked `ttm:role="x-bg"` is shown
in smaller type beneath its line and swept on its own word timing, without the
parentheses that only set it apart inside the line. When `ttm:agent` names
more than one singer, lines led by a singer other than the first declared
person are set from the far side; a `group` agent is never set apart. Edited
sidecars keep both. LyricsPlus word timing derived from Apple Music keeps its
backing vocals and duet singers the same way. External timed lyrics gain music notes at a long
intro or a gap with a known end to the previous vocal cue.

External lookups can read song and artist credits from music video titles and
creditless anime opening or ending titles. TV edits, live recordings and
covers need matching version metadata and a closely matching duration from
an external source for timed lyrics. Captions identified by the playing video's
ID keep their own timing. When the original work can be confirmed, its lyrics
may be shown under **Original version (unsynced)**.

Enabled sources enter the lookup in the configured order. Additional sources
start while the first requests are pending, and the lookup closes when further
results cannot improve the selected match. The playback cache evicts
least-recently used lyrics within an 8 MiB estimated storage budget.

Lyrics Tools, in the song's menu and beside the lyrics, can time lyrics to the
recording, translate them, show how they are read and correct their spelling.
See [AI features](ai-features.md).

The search page also looks through the lyrics kept on the computer, and plays
a song from the line that was found. What it looks through is gathered when
something is searched for, without asking any service.

When checking synchronization, cover pause, seek in both directions, tempo
changes and audio-device recovery. The [CachyOS trial guide](cachyos-trial.md)
lists the hardware checks.
