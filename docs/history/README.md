# Historical records

These records describe their original branch snapshots and verification
environments. [Current product requirements](../../AGENTS.md) ·
[Current backend investigation](../youtube-music-backend.md)

## Audit, 27 November 2026 JST

- [Initial code review](audits/2026-11-27.md)
- [Initial verification](audits/2026-11-27-verification.md)
- [Remediation ledger](audits/2026-11-27-remediation.md)

The initial review and verification are retained from commit
`62683fa4e37c52ad78f0bffd6c22f35f5709423c`. The ledger includes the state
of the retired YouTube integration and earlier verification limits.

## Audit, 2 December 2026 JST

- [Dependencies, native UI, security and lyrics measurements](audits/2026-12-02.md)
- [クラウドでの性能・描画・依存関係監査](audits/2026-12-02-cloud.md)

## Audit, 3 December 2026 JST

- [全体監査・音声デコーダーの統合・依存関係の再評価](audits/2026-12-03.md)

## Maintenance, 8 December 2026 JST

- [クラウドでの保守・上流追従](audits/2026-12-08.md)

## Maintenance, 10–11 December 2026 JST

- [機能拡充・保守（2026-12-10）](audits/2026-12-10.md) and its [handoff](handoff-2026-12-10.md)
- [UI 改善・AI 統合・音声の修正（2026-12-11）](audits/2026-12-11.md)
- [歌詞・再生・ライブラリの機能拡充（2026-12-11〜12）](audits/2026-12-11-features.md)

## Lyrics alignment, November 2026 JST

- [Alignment Lab の強制アラインメントのモデル評価](lyrics-alignment-models-2026-11.md) and its [CPU measurements](lyrics-alignment-cpu-2026-11-27.json). The tool is part of Swiftify since 2026-12-11: [AI features](../ai-features.md)

## Source reviews

- [Refryt, Limusic and Raaga](source-reviews/youtube-music-client-comparison.md)
- [MusicBeatSP](source-reviews/musicbeatsp-source-review.md)
- [MusicBeatSP の再調査と外部歌詞の実通信](source-reviews/lyrics-sources-and-musicbeatsp-2026-12-02.md)
- [OSS 音楽プレイヤーの機能調査と移植（2026-12-09）](source-reviews/oss-player-feature-survey-2026-12-09.md)

These snapshots preserve source observations, test conditions and credits
for the previously examined revisions.

## Repository provenance

The 28 November 2026 mapping files retain the references and commit identities
from a prior co-author trailer migration.
[Branch mapping](repository/coauthor-20261128-branches.tsv) ·
[Commit mapping](repository/coauthor-20261128-commits.tsv)

- [main への統合とブランチの整理（2026-12-11）](repository/consolidation-2026-12-11.md)
