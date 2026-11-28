# Symphonia MKV demuxer

Swiftify vendors `symphonia-format-mkv` 0.6.1 from [the upstream release](https://github.com/pdeljanov/Symphonia/releases/tag/v0.6.1)
at commit `ee35874b571a35a9a6e15d3bc9a3aaf8f11fbeee`. The registry archive
SHA-256 is `d015c5c0558864665894b3f4cbd95e10abb01b9c868e751c72670f326a56360e`.
The source retains the authors' notices and the [MPL-2.0 license](symphonia-format-mkv/LICENSE).

The original demuxer read `CueTime` as nanoseconds and used it as the
`Cluster Timestamp` when seeking to a block. Cue points identify their indexed
blocks in Segment Ticks. The patch compares times in Segment Ticks, finds a
preceding cue, prefers cues for the selected track, and reads the actual cluster timestamp before
looking for the requested block. This reads within the indexed cluster even
when an optional block offset is available. Failed indexed seeks restore the
old iterator, cluster and buffered packets. Backward seeks can restore the
segment ancestor after EOF.
[Matroska specification](https://www.rfc-editor.org/rfc/rfc9559.html#section-5.1.5.1.1)

When an upstream release passes `webm_opus_seeks_to_the_correct_audio_across_clusters`
with the upstream reader, remove this vendored crate and its dependency, restore
Symphonia's `mkv` feature and default probe, and update both Cargo lockfiles
and the packaged source notice.
