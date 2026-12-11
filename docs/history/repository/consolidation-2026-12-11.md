# main への統合とブランチの整理 2026-12-11 JST

利用者の指示で、`integration` を `main` に統合し、Draft PR 21 件とその作業ブランチを整理した。上流リポジトリには変更を加えていない。履歴の書き換えと強制 push は行っていない。

## main

`main`（上流の `51dd3ef`）は `integration` の祖先だったので、早送りで統合した。以後は `main` を開発の中心とする。

## Draft PR

どの PR も、先端のファイル一式がそのまま `integration` の履歴にある。2026-11-28 に共同著者の表記を直したときにコミットのハッシュが変わったため、GitHub の上ではマージ済みと判定されない。PR のブランチを改めてマージすると、同じ変更が別のハッシュで二重に残り、後で取り除いた YouTube Data API・Google OAuth の実装（#1〜#4、#8、#18）にも触れる。そこでマージせず、取り込み済みとして閉じた。

「統合後のコミット」は、PR の先端と同じファイル一式を持つ `main` のコミット。#16 は文書だけの PR で、内容は監査記録に移してある。

| PR | ブランチ | 先端 | 統合後のコミット | 題名 |
| --- | --- | --- | --- | --- |
| #1 | `youtube/data-api` | `8f98152` | `373ea43` | Add official YouTube Data API transport |
| #2 | `youtube/google-oauth` | `b711903` | `7b6dcda` | Add Google desktop OAuth with PKCE |
| #3 | `youtube/desktop-client` | `d380fbc` | `541e26c` | Add the native YouTube workspace |
| #4 | `youtube/package-ci` | `c40db6d` | `82a5a0c` | Test and package the YouTube client on Linux and Windows |
| #5 | `youtube/native-audio` | `d012ad1` | `3d782d9` | Build a native Rust audio engine for Swiftify |
| #6 | `youtube/opus-playback` | `441742f` | `c144f2b` | Decode Opus in native playback and the Qt local library |
| #7 | `youtube/lyrics-sync` | `1ac3176` | `2812e7f` | Synchronize local lyrics with adjustable timing |
| #8 | `youtube/native-catalogue` | `bdcb084` | `1791ec8` | Browse the YouTube catalogue in the native Qt interface |
| #9 | `youtube/media-source` | `7634e88` | `c1445d1` | Accept reopenable media sources in the native engine |
| #10 | `youtube/output-devices` | `051ae46` | `5e71c17` | Select native output devices and preserve playback on reopen |
| #11 | `youtube/playback-contracts` | `fd66a52` | `3631f1e` | Harden native media reads, WebM codecs and desktop audio recovery |
| #12 | `youtube/local-lyric-offsets` | `df10c1b` | `207c225` | Save lyric delay per track and document the MusicBeatSP source review |
| #13 | `codex/timed-lyrics` | `b377790` | `5721085` | Show Enhanced LRC and TTML word cues and save local lyric edits |
| #14 | `codex/native-playback-clock` | `db487a1` | `480c55a` | Share the native PCM renderer and drive Qt from the local presentation clock |
| #15 | `codex/alignment-lab` | `abfcdf6` | `dddfc6b` | Add Alignment Lab for offline lyric alignment and model benchmarking |
| #16 | `codex/code-review` | `cab72b8` | `docs/history/audits/2026-11-27*.md` | Record the Swiftify code review and Linux verification |
| #17 | `codex/security-stack` | `57e0553` | `9556542` | Integrate the reviewed Swiftify desktop drafts for remediation |
| #18 | `codex/google-api-safety` | `ee1f486` | `99ed5ac` | Honor Google authorization and YouTube API limits |
| #19 | `codex/optional-spotify` | `f8ba34a` | `802a32b` | Make Spotify opt-in and support local-only builds |
| #20 | `codex/desktop-hardening` | `be73d1f` | `b86470e` | Harden Swiftify file, network and process boundaries |
| #21 | `codex/dependency-security` | `f469996` | `118cd37` | Update audited dependencies and record build provenance |

## ブランチ

| ブランチ | 扱い |
| --- | --- |
| `integration` | `main` に統合したので削除 |
| 上の PR のブランチ（21本） | 内容が `main` にあるので削除 |
| `backup/integration-pre-attribution-20261128` | `main` の `36f5043` とファイル一式が同じなので削除 |
| `backup/pre-coauthor-20261128` | 表記を直す前の PR の先端を束ねたもの。変更はすべて `main` にあるので削除 |
| `experiment/wayland-suspended-workaround` | 残す。`main` にない試作で、採否は上流の状況を見て判断する（[経緯](../../wayland-workspace-rendering.md)） |

直す前と後のハッシュの対応は [coauthor-20261128-commits.tsv](coauthor-20261128-commits.tsv) にある。PR の先端のコミットは、ブランチを消しても GitHub の `refs/pull/<番号>/head` から取得できる。
