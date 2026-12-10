# AI 機能

歌詞の翻訳、読みがな、タイミング補正、表記の補正を、外部サービスや API キーを使わずにこのパソコンで行う。曲も歌詞も外部へ送らない。通信は、利用者がモデルのダウンロードを押したときに Hugging Face から取得する場合に限る。

## 画面

- **歌詞ツール**（曲のメニュー、歌詞パネルと没入プレーヤーの右下のボタン）: 訳文と読みがなの表示、曲のずれの調整、AI によるタイミング補正、表記の補正、歌詞ファイルの関連付け。
- **設定 → AI**: モデルのダウンロードと削除、翻訳先の言語、実行する装置（自動・GPU・CPU）。
- 処理中は歌詞の下に進み具合を表示し、いつでも中止できる。タイミング補正の結果は試してから保存する。保存後も「元に戻す」で直前の歌詞に戻せる。

## 構成

推論は `swiftify-ai`（[`ai/`](../ai/)、Rust）という補助プログラムが行う。最初に使うときに起動し、45 秒間使わなければ終了する。使わない間は、本体のメモリにも CPU にも何も加わらない。モデルの異常や GPU ドライバーの障害は本体に波及しない。中止は補助プログラムの終了で行い、途中の結果は残らない。

| 部分 | 担当 |
| --- | --- |
| `ai/src/timing.rs`・`ctc.rs`・`kana.rs` | 歌詞と歌声の CTC 強制アライメント（rten、CPU） |
| `ai/src/language.rs` | 翻訳（llama.cpp、Vulkan または CPU） |
| `ai/src/reading.rs` | ふりがなとローマ字（Lindera と IPADIC） |
| `ai/src/spelling.rs` | 中国語字体の漢字の検出（OpenCC の字体表と IPADIC） |
| `src/ai/AiHelper` | 補助プログラムの起動、1 行 1 件の JSON による要求と応答、中止 |
| `src/ai/AiModels` | モデルの一覧、ダウンロード（中断からの再開、SHA-256 の照合）、削除 |
| `src/ai/LyricsTools` | 歌詞への適用、試聴、保存、取り消し、翻訳の保存（最大 1,000 曲） |
| `spotify-core/src/hearing.rs` | 解析用の 16 kHz モノラル音声。ローカルファイルか、再生中の YouTube Music の曲を低い音質で読み直す。ファイルには残さない |

補助プログラムは `SWIFTIFY_WITH_AI`（Linux では既定で有効）でビルドする。ビルドには `clang`（libclang）が要る。`vulkan-headers`・`spirv-headers`・`shaderc` があれば GPU に対応する。補助プログラムがない構成では、AI の項目だけが表示されない。

## モデル

配布物には含めない。リビジョンとハッシュを固定している（`src/ai/AiModels.cpp`）。

| モデル | 用途 | 容量 | ライセンス |
| --- | --- | --- | --- |
| [Hy-MT3 1.8B](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF)（Q4_K_M） | 翻訳（軽量） | 1.35 GB | Apache-2.0 |
| [Hy-MT3 7B](https://huggingface.co/tencent/Hy-MT3-7B-GGUF)（Q4_K_M） | 翻訳（高精度） | 5.15 GB | Apache-2.0 |
| [Japanese HuBERT v4](https://huggingface.co/air-air/japanese-hubert-base-phoneme-ctc-v4-ONNX)（INT4） | 日本語のタイミング | 63 MB | Apache-2.0 |
| [MMS 300M](https://huggingface.co/romara-labs/mms-300m-1130-forced-aligner-ONNX)（INT8） | 全言語のタイミング | 356 MB | CC BY-NC 4.0（非営利） |

読みがなと表記の補正はモデルを必要としない。

採用しなかったもの:

- **PLaMo 翻訳**（MusicBeatSP が使うモデル）: 非営利・独自ライセンスで、使用した llama.cpp がトークナイザーに対応していない。
- **言語モデルによる表記の補正**（MusicBeatSP の方式）: 歌詞を書き換えてしまうおそれがある。字体の変換表と辞書で、直した理由が分かる範囲に限った。日本語の UI 文 20,000 件での誤検出は 5 件で、原因の字を表から外した。
- **Qwen3-ForcedAligner、WhisperX、SOFA**: 比較は[過去の評価](history/lyrics-alignment-models-2026-11.md)を参照。

## 実測（2026-12-11、i7-13700H・RTX 4060 Laptop・CachyOS）

| 処理 | 条件 | 時間 | メモリ |
| --- | --- | --- | --- |
| 翻訳 1.8B | GPU、16 行 | 1.3〜1.8 秒（読み込み 0.5〜1 秒を除く） | VRAM 約 1.3 GB、RSS 約 0.5 GB |
| 翻訳 1.8B | CPU、16 行 | 7.8 秒 | RSS 約 1.9 GB |
| 翻訳 7B | GPU、16 行 | 3.9〜8.4 秒（読み込み 1.5〜3 秒を除く） | VRAM 約 4.9 GB |
| タイミング HuBERT | 伴奏つき 238 秒 | 約 10 秒 | RSS 316 MB |
| タイミング MMS | 伴奏つき 238 秒 | 約 20〜24 秒 | RSS 739 MB |

行の開始時刻の誤差は、伴奏を混ぜた JSUT-song 070 を 18 回つないだ音源で HuBERT が平均 37.5 ms（最大 74 ms）、MMS が平均 47 ms（最大 91 ms）。同じ歌声の繰り返しなので、実際の楽曲の精度を表すものではない。GPU での初回の翻訳は、シェーダーの準備に約 20 秒かかる。
