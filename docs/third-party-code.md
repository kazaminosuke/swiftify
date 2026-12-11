# 第三者のコードとクレジット

Swiftify 本体のライセンスは GPL-3.0-or-later。再利用の方針は [AGENTS.md の「OSS コードの再利用とライセンス」](../AGENTS.md#oss-コードの再利用とライセンス) にある。この文書には、移植・翻案したコードと、アイデアだけを参考にした機能を記録する。依存ライブラリのライセンス文は [packaging/licenses](../packaging/licenses/) にある。

## 移植・翻案したコード

コードに依拠した移植。元のライセンスを引き継ぎ、該当箇所に出典、著作権表示、ライセンス、改変した旨を残している。

| Swiftify の箇所 | 元のコード | ライセンス | 表示 |
| --- | --- | --- | --- |
| `third_party/material-color-utilities` | Google Material Color Utilities | Apache-2.0 | 同梱の LICENSE |
| `third_party/rounded-polygon-qmljs` | rounded-polygon-qmljs | Apache-2.0 | 同梱の LICENSE |
| `spotify-core/src/youtube/catalogue.rs`（ホームの応答構造、時刻付き歌詞、プレイリスト編集） | Caya innertube-rs `8c212db`、ytmapi-rs、ytmusicapi `28e00dd` | MIT | `catalogue-NOTICES.txt` |
| `spotify-core/src/youtube/resolver_assets/CAYA.js`、`resolver.rs` のプレーヤー判定 | Caya innertube-rs `src/utils/decipher.rs` | MIT | `resolver_assets/NOTICE.md` |
| `resolver_assets/yt.solver.*.min.js` | yt-dlp/ejs 0.8.0（ytm-rs `90b86ac` 経由、未改変） | Unlicense（同梱の meriyah は ISC、astring は MIT） | `resolver_assets/NOTICE.md` |
| `spotify-core/src/crossfeed.rs`（ヘッドホンのクロスフィード） | libbs2b 3.1.0 `src/bs2b.c` の `init` と `cross_feed_d`（Boris Mikhaylov） | MIT | ファイル先頭の著作権表示と許諾文、`packaging/licenses/libbs2b.LICENSE` |
| `src/playback/WeightedShuffle.cpp`（よく聴く曲を先にするシャッフル） | MusicBeatSP `QueueShuffle.kt` の `weightedShuffle`・`weightedScore`・`avoidIdentityShuffle`（`913376c`） | GPL-3.0-only | ファイル先頭の SPDX（`GPL-3.0-only`）、出典、改変の旨と日付 |
| `spotify-core/src/youtube/lrclib.rs` の `strip_paired_chinese_translations` | MusicBeatSP `NetEaseLyrics.kt` の `removePairedChineseTranslationRows`（2026-12-01） | GPL-3.0-only | 関数のコメントとファイル先頭の SPDX（`GPL-3.0-or-later AND GPL-3.0-only`） |
| `ai/data/kanji.txt`（中国語字体と日本語字体の対応表） | OpenCC の `STCharacters.txt`・`JPShinjitaiCharacters.txt`（`e527f74`） | Apache-2.0 | ファイル先頭の出典と改変の旨、`packaging/licenses/opencc.LICENSE` |
| `swiftify-ai` に組み込む辞書 | mecab-ipadic 2.7.0-20070801（Lindera 7.4.0 経由） | NAIST・ICOT の条件 | `packaging/licenses/mecab-ipadic.NOTICE` |
| `swiftify-ai` に組み込む llama.cpp | llama-cpp-2 0.1.161 に同梱 | MIT | `packaging/licenses/llama.cpp.LICENSE`。ほかの crate は `ai-crates.LICENSE` |
| `ai/src/ear.rs`・`sound.rs`（聴き取りモデルの推論と特徴量）、`ai/data/letters.txt`・`ear.bin`（語彙と小さな重み） | w2v-bert-2.0-music-lyrics-ctc `1be9145`（mrfakename）、構造は Hugging Face Transformers の Wav2Vec2-BERT | MIT（Transformers は Apache-2.0） | `letters.txt` の先頭、`packaging/licenses/w2v-bert-lyrics.LICENSE` |

## アイデアだけを参考にした機能

実装コードは複製せず、Swiftify の構造に合わせて書いた。ライセンス上の義務はないが、出典をコミットとここに残す。

| 機能 | コミット | 参考元 |
| --- | --- | --- |
| 歌詞の冒頭・末尾のクレジット行を除く処理 | 2026-12-11 | Lyricify Lyrics Helper、SPlayer |
| A-B リピート、シークバーのホバー歌詞 | `3ce1e4e` | Audacious、fooyin、MusicBeatSP、SPlayer |
| 歌詞タイミングダイアログ、全曲共通オフセット | `aef9488` | SPlayer、MusicBeatSP |
| 曲ごとのデスクトップ通知 | `9821f26` | Strawberry、Quod Libet、DeaDBeeF、fooyin、Feishin |
| 長い曲の再開位置（しきい値と保持数は Swiftify 独自） | `5f41f80` | MusicBeatSP `LongTrackResumeStore` |
| ReplayGain のモードとプリアンプ | `2b63121` | Quod Libet、Auxio、fooyin、Strawberry |
| キューの残り時間 | `83c2ab1` | RiMusic |
| スリープタイマーの N 曲後 | `150da6e` | Namida（EULA のため、コードは参照していない） |
| 同じアルバムの曲同士はクロスフェードしない | 2026-12-10 | Strawberry の `no_crossfade_same_album` |
| 左右バランス・モノラル・左右入替 | 2026-12-10 | MusicBeatSP、Quod Libet |
| AutoEq・Equalizer APO のパラメトリック EQ の読み込み（フィルター式は RBJ Audio EQ Cookbook） | 2026-12-10 | MusicBeatSP の AutoEQ と `EelEqParser`、AutoEq の ParametricEQ.txt 形式 |
| アルバム・プレイリスト別の再生プロファイル（速度・EQ・クロスフェード・無音スキップ） | 2026-12-10 | MusicBeatSP の `PlaylistPlaybackProfile`（0e17fe79、83f5549） |
| 無音スキップ（長い無音を両端だけ残して縮め、時計は省いた分だけ進める） | 2026-12-10 | MusicBeatSP が使う Media3 の `SilenceSkippingAudioProcessor`。閾値と保持時間の考え方のみで、コードは Swiftify 独自 |
| アーティストページの署名・ロゴと外部メタデータ（Wikidata・Wikipedia・Commons） | 2026-12-10 | MusicBeatSP v3.4.3 の `ArtistSignatures.kt`・`AppleArtistLogo.kt`・`AppleArtistArt.kt`（表示の発想のみ。データ源とコードは独自） |
| アーティストを分散するシャッフル（アーティストごとに等間隔へ配置） | 2026-12-10 | Martin Fiedler「The art of shuffling music」（2009）の balanced shuffle の考え方。コードは独自 |
| 履歴の一時停止（ローカル統計・YouTube Music の履歴・検索を同時に止める） | 2026-12-10 | Metrolist の `pauseListenHistory`・`pauseSearchHistory`、RiMusic、OuterTune（発想のみ。期限付きの停止、停止中に始まった曲の扱いは独自） |
| 一覧の絞り込み構文（`artist:` などのキー、除外、引用符、長さの比較）と、かな・幅・アクセントを区別しない照合 | 2026-12-10 | Quod Libet の検索構文、Strawberry・Tauon の絞り込み（発想のみ。構文は簡略化し、かなの扱いは独自） |
| 波形シークバーとテンポ推定（スペクトル流束の自己相関、120 BPM を中心とする対数正規の重み） | 2026-12-10 | librosa の `onset_strength`・`tempo`（ISC、考え方のみ）、Namida・SoundCloud 型の波形シークバー（表示の発想のみ）。コードは独自 |
| 歌詞の翻訳・表記の補正を曲の画面から行い、軽量・高精度のモデルを選ぶ | 2026-12-11 | MusicBeatSP v3.4.4 の歌詞翻訳と表記補正（発想のみ。モデル、プロンプト、補正の方式は独自） |

## 参照プロジェクトのライセンス

2026-12-10 に `references/` の LICENSE と各ファイルのヘッダー、パッケージの宣言を確認した。「GPL-3.0」とだけ書かれ、ヘッダーに「or any later version」がないものは GPL-3.0-only として扱う。

| ライセンス | プロジェクト | Swiftify での扱い |
| --- | --- | --- |
| GPL-3.0-or-later | Strawberry、fooyin、Auxio、Kreate、Tauon、amberol、Gramophone（ほとんどのファイル。一部は BSD-2-Clause） | そのまま取り込める |
| GPL-3.0-only（版の指定は3のみ） | MusicBeatSP（USB 出力の一部は LGPL-3.0-only）、Metrolist、OuterTune、SimpMusic、RiMusic、Feishin、LDDC、InnerTubeX | 取り込めるが、移植部分は GPL-3.0-only として表示する |
| GPL-2.0-or-later | Quod Libet、cmus、kew | GPL-3.0 を選んで取り込める |
| LGPL-2.1・GPL-2.0（DeaDBeeF のプラグイン） | DeaDBeeF のプラグイン | ファイルごとに「or later」を確認する。GPL-2.0-only は取り込めない |
| AGPL-3.0 | SPlayer（AGPL-3.0）、AMLL（AGPL-3.0-only）、Spotube（AGPL-3.0-or-later） | GPL-3.0 第13条で結合できる。取り込んだ部分は AGPL-3.0 のまま残り、その条件も満たす必要がある。必要性が高い場合に限り、ファイル単位で分けて取り込む |
| zlib | DeaDBeeF 本体と Plugin SDK | 出所を偽らず、改変を明示すれば取り込める |
| BSD-2-Clause・BSD-3-Clause | Audacious（BSD-2-Clause）、rmpc（BSD-3-Clause） | 著作権表示と許諾文を残せば取り込める |
| MIT・Apache-2.0・MPL-2.0・Unlicense | ytmusicapi、YouTube.js、ModernTube、caya innertube-rs、youtui、pear-desktop（MIT）、Lyricify Lyrics Helper、YouLyPlus（Apache-2.0）、Symphonia（MPL-2.0）、ejs（Unlicense） | 許諾文を同梱すれば取り込める。MPL-2.0 はファイル単位で MPL を維持する |
| PolyForm Strict 1.0.0 | Harmonoid | 改変と再配布を認めないため、コードは使わない |
| 独自の EULA | Namida | コードは使わない |
| ライセンスなし | beautiful-lyrics、faraday、ytdlp-jsc | 権利者の許諾がないため、コードは使わない |

モデルやデータはコードと別に扱う。AI 機能のモデルはどれも同梱せず、利用者が選んだものを配布元から取得する。タイミング補正の MMS 300M は CC BY-NC 4.0 なので、設定画面に「商用利用はできません」と表示する。一覧は [AI 機能](ai-features.md#モデル)。

## 外部データの利用条件

| データ | 使う機能 | 条件と対応 |
| --- | --- | --- |
| Wikidata の項目（説明、日付、出身地、ジャンル、リンク、ファイル名） | アーティスト情報（D15） | CC0。表示義務はないが、出典として Wikidata へのリンクを置く |
| Wikipedia の要約（REST API `page/summary`） | アーティスト情報 | CC BY-SA 4.0。要約の下に「Wikipedia より、CC BY-SA 4.0」と記事へのリンクを表示する。改変せず、長さだけ制限する |
| Wikimedia Commons の署名・ロゴ・写真 | アーティスト情報 | ファイルごとのライセンス。Commons の `extmetadata` から作者とライセンス名を取り、画像の下に表示し、ファイルページへのリンクを付ける。Commons にない（フェアユースの）ロゴは表示しない |
| Wikimedia の API 全般 | アーティスト情報 | キー不要。User-Agent ポリシーに従い `Swiftify/<版> (https://github.com/swiftify-org/swiftify) Qt` を送る。1人のアーティストにつき最大6件、結果を30日間保存して再取得を抑える。設定がオフの間は一切送らない |
