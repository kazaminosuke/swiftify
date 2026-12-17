# 第三者のライセンスとクレジット

Material Audio（リポジトリ名 swiftify）に含まれる第三者のもの、配布物に同梱・リンクするもの、使う外部サービス、アイデアだけを参考にしたものを、このファイル1つにまとめた。ライセンス文そのものは配布物に同梱するファイル（[`packaging/licenses/`](packaging/licenses/) ほか、各節に記載）にある。

- 確認日: 2026-12-17。対象は `main` の `00efe01`。
- 作業ブランチ `claude/material-audio-overhaul-20261214`（`cd1f1b7`、main 未マージ）は、Cargo.toml・Cargo.lock・CMake の依存関係・`third_party/` を変えていない。差分は `qt.NOTICE.in` と `cmake/BuildProvenance.cmake` の表示名（Swiftify → Material Audio）だけで、追加の依存関係はない。
- Rust クレートの一覧は `cargo about`（0.9.3）で Cargo.lock から作り直し、同梱の [`rust-crates.LICENSE`](packaging/licenses/rust-crates.LICENSE) と [`ai-crates.LICENSE`](packaging/licenses/ai-crates.LICENSE) のクレート一覧と一致することを確かめた。
- 法的な判断を確定するものではない。判断できなかった点は「未確認」と書いた。

## 目次

1. [本体のライセンス](#1-本体のライセンス)
2. [配布形態ごとの同梱物](#2-配布形態ごとの同梱物)
3. [リポジトリに同梱した第三者のコード](#3-リポジトリに同梱した第三者のコード)
4. [移植・翻案したコード](#4-移植翻案したコード)
5. [リンクするライブラリとランタイム](#5-リンクするライブラリとランタイム)
6. [フォント・アイコン・画像](#6-フォントアイコン画像)
7. [AI モデルとデータ](#7-ai-モデルとデータ)
8. [Rust クレート](#8-rust-クレート)
9. [ビルドと開発だけに使うもの](#9-ビルドと開発だけに使うもの)
10. [外部サービスとデータ](#10-外部サービスとデータ)
11. [アイデアだけを参考にしたもの（コードは含まない）](#11-アイデアだけを参考にしたものコードは含まない)
12. [参照プロジェクトのライセンス](#12-参照プロジェクトのライセンス)
13. [このファイルの更新方法](#13-このファイルの更新方法)

## 1. 本体のライセンス

| 対象 | ライセンス | 著作権表示 | 出典 |
| --- | --- | --- | --- |
| Material Audio 本体（C++・QML・Rust・シェーダー・Swift） | GPL-3.0-or-later（[LICENSE](LICENSE)） | Copyright (C) 2026 shred0s、上流の貢献者、kazaminosuke ほか。各ファイル冒頭の表示に従う | このリポジトリ |
| 上流の Swiftify | GPL-3.0-or-later | Copyright (C) 2026 shred0s と [上流の貢献者](https://github.com/swiftify-org/swiftify/graphs/contributors) | [swiftify-org/swiftify](https://github.com/swiftify-org/swiftify)。このリポジトリはそのフォーク |
| GPL-3.0-only の部分 | GPL-3.0-only | 移植元の表示（[4 節](#4-移植翻案したコード)） | `src/playback/WeightedShuffle.cpp`、`spotify-core/src/youtube/lrclib.rs` の `strip_paired_chinese_translations`、研究用の `tools/pyshiro/` |
| iPad 用レシーバー（`receiver/`） | GPL-3.0-or-later | 本体と同じ | このリポジトリ。Apple の Network・CryptoKit・AVAudioEngine を直接使い、第三者のコードは含まない（`4c7b2a0` のコミットメッセージ） |
| YouTube Music 接続用の Firefox アドオン（`packaging/youtube-music-connect/`） | GPL-3.0-or-later | 本体と同じ | このリポジトリ |

GPL-3.0-only の部分を含むため、それを含む配布物全体は実質的に GPL-3.0 として扱う（「or later」による GPL の新しい版の選択は、GPL-3.0-only の部分には及ばない）。

### 上流 Swiftify から取り込んだ変更

上流（GPL-3.0-or-later）のコミットを選んで取り込んだもの。本体と同じライセンスで、記録は [docs/history/repository/upstream-2026-12-13.md](docs/history/repository/upstream-2026-12-13.md)。

| 取り込んだ箇所 | 上流のコミット | 作者 |
| --- | --- | --- |
| お気に入り・保存済みの曲の絞り込み（`deb16f0` ほか） | `4e40672`（#166） | HeyIly |
| `[noinc]` で版番号を上げない CI（`31cf45f`） | `6b4a08c` | David K |
| タッチ操作・オーバースクロール（`02b4410` ほか） | `70e387d`（#167） | TheFoxyyDev |
| Windows の音声スレッド優先度（`4d57417`） | `671eaef`（#168） | TheFoxyyDev |
| 手動で追加した曲を先に再生するキュー（`570d120`、`18b943f`、`ed12ca3` ほか、部分採用） | `32da07b`・`fb02eb5`・`7b5f0ff`・`dd1b5b7`（#169） | 上流 #169 の作者（記録に名前なし） |

## 2. 配布形態ごとの同梱物

`CMakeLists.txt` は、配布物に入るライセンス文を `share/licenses/swiftify/`（macOS はアプリの Resources）にインストールする。

| 配布形態 | 同梱・リンクするもの | 同梱するライセンス文 |
| --- | --- | --- |
| すべて | 本体、Rust の spotify-core（静的リンク）、material-color-utilities と rounded-polygon-qmljs（ソースからビルド）、qrcodegen、YouTube 用のリゾルバー資産、Material Symbols Rounded と Google Sans Flex（ダウンロードしたフォント） | `LICENSE`、`rust-crates.LICENSE`、`material-color-utilities.LICENSE`、`rounded-polygon-qmljs.LICENSE`、`youtube-resolver.NOTICE`、`CAYA-LICENSE.txt`、`EJS-LICENSE.txt`、`EJS-DEPENDENCIES.txt`、`QUICKJS-LICENSE.txt`、`RQUICKJS-LICENSE.txt`、`ytmapi-rs.LICENSE`、`qrcodegen.LICENSE`、`catalogue-NOTICES.txt`、`libbs2b.LICENSE`、`material-symbols.LICENSE`、`build-provenance.txt`。Google Sans Flex の `GoogleSansFlex-OFL.txt` はフォントと同じフォルダー |
| AI 補助プログラム付き（Linux の既定） | `swiftify-ai`（Rust、llama.cpp・ggml・Lindera と IPADIC・RTen を静的リンク） | `ai-crates.LICENSE`、`llama.cpp.LICENSE`、`mecab-ipadic.NOTICE`、`w2v-bert-lyrics.LICENSE`、`opencc.LICENSE` |
| Linux のリリース tarball（`tools/build-linux-tarball.sh`） | 上記に加え、linuxdeploy が集める Qt 6.12.1 のライブラリ・プラグイン、QCoro、QtKeychain（Spotify 有効時）、TIFA 用の ONNX Runtime 1.32.0・libarchive・FFmpeg の libswresample/libavutil と、それらが依存する共有ライブラリ | 上記に加え、`qt.LICENSE`、`qt.NOTICE`、`qcoro.LICENSE`、`qtkeychain.LICENSE`、`ai-runtime.txt` と `tifa-runtime/`（ONNX Runtime の LICENSE・ThirdPartyNotices、ディストリビューションの copyright ファイル、`tools/linux-ai-runtime.sh` が集める） |
| Arch（PKGBUILD）・RPM・CachyOS 向け | Qt などはシステムのパッケージを使う | 「すべて」と AI の行 |
| Windows の zip | Qt 6.12.1 のキット、QCoro、QtKeychain、MSVC ランタイム（MSVC ビルド）または MinGW の `libstdc++-6.dll`・`libgcc_s_seh-1.dll`・`libwinpthread-1.dll`（MinGW ビルド） | 「すべて」の行、Qt・QCoro・QtKeychain の行、`qt-6.12.1-windows-msvc.sha256` |
| macOS の dmg | Qt 6.12.1 のフレームワーク（macdeployqt）、QCoro と QtKeychain（静的リンク） | 「すべて」の行、Qt・QCoro・QtKeychain の行 |

## 3. リポジトリに同梱した第三者のコード

ソースごとリポジトリに置き、ビルドして配布物に含めるもの。

| 名前 | 場所 | 用途 | ライセンス | 著作権表示 | 出典 | ライセンス文 |
| --- | --- | --- | --- | --- | --- | --- |
| material-color-utilities（C++ の一部） | `third_party/material-color-utilities/` | 種の色から Material 3 の配色を作る | Apache-2.0 | Copyright 2021 Google LLC | [material-foundation/material-color-utilities `5b3618b`](https://github.com/material-foundation/material-color-utilities/tree/5b3618b16fdc3825e21d5679bafd144662088ea1)。`cpp/` のみ。量子化器と `score` を除き、`snprintf` と `std::abs` に変更（同フォルダーの README） | `third_party/material-color-utilities/LICENSE` |
| rounded-polygon-qmljs | `third_party/rounded-polygon-qmljs/` | Material 3 の35種の図形と形の変形。ビルド時に `tools/shape_atlas` が距離場に変換する | Apache-2.0 | LICENSE の著作権行は雛形（`Copyright [yyyy] [name of copyright owner]`）のまま。end-4 による、Knugel の [rounded-polygon-ts](https://github.com/Knugel/rounded-polygon-ts) と androidx の graphics-shapes の移植 | [end-4/rounded-polygon-qmljs `e31ec4c`](https://github.com/end-4/rounded-polygon-qmljs/tree/e31ec4cb4ebf6a46b267f5c42eabf6874916fa16)（end-4/dots-hyprland が固定する版）。例と ShapeCanvas を除外 | `third_party/rounded-polygon-qmljs/LICENSE` |
| QR Code generator（C 版） | `third_party/qrcodegen/` | iPad 接続用の QR コードをローカルで作る | MIT | Copyright (c) Project Nayuki | [nayuki/QR-Code-generator v1.8.0 `720f62b`](https://github.com/nayuki/QR-Code-generator/tree/720f62bddb7226106071d4728c292cb1df519ceb/c)。行末空白のみ除去（2026-12-13） | [`packaging/licenses/qrcodegen.LICENSE`](packaging/licenses/qrcodegen.LICENSE) |
| librespot-core 0.8.0（改変版） | `spotify-core/vendor/librespot-core/` | Spotify のセッション（`[patch.crates-io]` で差し替え） | MIT | Copyright (c) 2015 Paul Lietar | [librespot-org/librespot](https://github.com/librespot-org/librespot) | 同フォルダーの `LICENSE`、`rust-crates.LICENSE` |
| symphonia-format-mkv 0.6.1（改変版） | `native-audio/vendor/symphonia-format-mkv/` | MKV/WebM の分離。クラスターをまたぐシークを修正（`db9b595`） | MPL-2.0 | Symphonia の貢献者（Philip Deljanov ほか） | [pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | 同フォルダーの `LICENSE`、`rust-crates.LICENSE` |
| yt-dlp/ejs 0.8.0 の `yt.solver.core.min.js`・`yt.solver.lib.min.js`（未改変） | `spotify-core/src/youtube/resolver_assets/` | YouTube のプレーヤースクリプトの解読 | Unlicense。同梱の meriyah 6.1.4 は ISC、astring 1.9.0 は MIT | meriyah: Copyright (c) 2019 and later, KFlash and others。astring: Copyright (c) 2015, David Bonnet | [yt-dlp/ejs `40b7a7d`](https://github.com/yt-dlp/ejs/tree/40b7a7d)。[ytm-rs `90b86ac`](https://github.com/grapedjuice/ytm-rs/tree/90b86acdd81b127884eb3852d3557f24c8623e1d/assets/ejs) から取得 | `EJS-LICENSE.txt`、`EJS-DEPENDENCIES.txt`、`NOTICE.md` |
| CAYA.js | 同上 | プレーヤーの判定と解読 | MIT | Copyright (c) 2021 LuanRT、Copyright (c) 2026 Caya8205 | [caya8205-2/innertube-rs `8c212db`](https://github.com/caya8205-2/innertube-rs/tree/8c212dbbb6b7eabed09d1201ede48fc2010e5a55) の `src/utils/decipher.rs` を翻案 | `CAYA-LICENSE.txt` |

## 4. 移植・翻案したコード

コードに依拠した移植。元のライセンスを引き継ぎ、該当箇所に出典、著作権表示、ライセンス、改変した旨を残している。

| Swiftify の箇所 | 元のコード | ライセンス | 著作権表示と許諾文の場所 |
| --- | --- | --- | --- |
| `native-audio/src/windows_priority.rs` と出力・デコードの呼び出し箇所 | [Swiftify #168、TheFoxyyDev、`671eaef`](https://github.com/swiftify-org/swiftify/commit/671eaef3a713a37676a955b402701c0e21b69fa2) の Windows 音声スケジューリングを共通デバイス層向けに改変 | GPL-3.0-or-later | `windows_priority.rs` 冒頭の出典・著作権表示・改変日。既存の `windows` 0.54.0 の許諾文は `rust-crates.LICENSE` |
| `third_party/qrcodegen`（iPad 接続用 QR コード） | [Project Nayuki QR Code generator v1.8.0、C 版](https://github.com/nayuki/QR-Code-generator/tree/720f62bddb7226106071d4728c292cb1df519ceb/c) の `qrcodegen.c` と `qrcodegen.h`。2026-12-13 に行末空白のみ除去 | MIT | 各ファイル冒頭、`packaging/licenses/qrcodegen.LICENSE` |
| `third_party/material-color-utilities` | Google Material Color Utilities | Apache-2.0 | 同梱の LICENSE |
| `qml/motion/OverscrollStretch.qml`・タッチ操作・`tests/tst_views.cpp` | [Swiftify #167、TheFoxyyDev、`70e387d`](https://github.com/swiftify-org/swiftify/commit/70e387d5c19d7c252660a2735d48f55fb9e148b6) を 2026-12-13 に改変。スクロール方向を軸ごとに限定し、端に近づいたときの速度を補正 | GPL-3.0-or-later | 元ファイルの著作権表示（2026 shred0s）、出典、改変日。比較用の上流版はテスト時にローカル Git から読み込む |
| `third_party/rounded-polygon-qmljs` | rounded-polygon-qmljs | Apache-2.0 | 同梱の LICENSE |
| `spotify-core/src/youtube/catalogue.rs`（ホームの応答構造、時刻付き歌詞、プレイリスト編集） | Caya innertube-rs `8c212db`、ytmapi-rs、ytmusicapi `28e00dd` | MIT | `spotify-core/src/youtube/catalogue-NOTICES.txt`（Copyright (c) 2021 LuanRT、2026 Caya8205、2026 sigma67）、`packaging/licenses/ytmapi-rs.LICENSE`（Copyright (c) 2020 sigma67、2023 nick42d） |
| `spotify-core/src/youtube/resolver_assets/CAYA.js`、`resolver.rs` のプレーヤー判定 | Caya innertube-rs `src/utils/decipher.rs` | MIT | `resolver_assets/NOTICE.md`、`CAYA-LICENSE.txt` |
| `resolver_assets/yt.solver.*.min.js` | yt-dlp/ejs 0.8.0（ytm-rs `90b86ac` 経由、未改変） | Unlicense（同梱の meriyah は ISC、astring は MIT） | `resolver_assets/NOTICE.md` |
| `spotify-core/src/crossfeed.rs`（ヘッドホンのクロスフィード） | [libbs2b](http://bs2b.sourceforge.net/) 3.1.0 `src/bs2b.c` の `init` と `cross_feed_d` | MIT | Copyright (c) 2005 Boris Mikhaylov。ファイル先頭と `packaging/licenses/libbs2b.LICENSE` |
| `src/playback/WeightedShuffle.cpp`（よく聴く曲を先にするシャッフル） | [MusicBeatSP](https://github.com/Kdroidwin/MusicBeatSP) `QueueShuffle.kt` の `weightedShuffle`・`weightedScore`・`avoidIdentityShuffle`（`913376c`） | GPL-3.0-only | Copyright (C) Kdroidwin and the MusicBeatSP contributors。ファイル先頭の SPDX（`GPL-3.0-only`）、出典、改変の旨と日付 |
| `spotify-core/src/youtube/lrclib.rs` の `strip_paired_chinese_translations` | MusicBeatSP `NetEaseLyrics.kt` の `removePairedChineseTranslationRows`（2026-12-01） | GPL-3.0-only | 関数のコメントとファイル先頭の SPDX（`GPL-3.0-or-later AND GPL-3.0-only`） |
| `ai/data/kanji.txt`（中国語字体と日本語字体の対応表） | [OpenCC](https://github.com/BYVoid/OpenCC) の `STCharacters.txt`・`JPShinjitaiCharacters.txt`（`e527f74`） | Apache-2.0 | Copyright Carbo Kuo and contributors。ファイル先頭の出典と改変の旨（2026-12-11）、`packaging/licenses/opencc.LICENSE` |
| `swiftify-ai` に組み込む辞書 | mecab-ipadic 2.7.0-20070801（[Lindera](https://github.com/lindera/lindera) 7.4.0 経由） | NAIST・ICOT の条件（BSD 系の独自条件） | `packaging/licenses/mecab-ipadic.NOTICE` |
| `swiftify-ai` に組み込む llama.cpp・ggml | llama-cpp-2 0.1.161 に同梱の [llama.cpp](https://github.com/ggml-org/llama.cpp) | MIT | Copyright (c) 2023-2026 The ggml authors。`packaging/licenses/llama.cpp.LICENSE`。ほかのクレートは `ai-crates.LICENSE` |
| `ai/src/ear.rs`・`sound.rs`（聴き取りモデルの推論と特徴量）、`ai/data/letters.txt`・`ear.bin`（語彙と小さな重み） | [w2v-bert-2.0-music-lyrics-ctc](https://huggingface.co/mrfakename/w2v-bert-2.0-music-lyrics-ctc) `1be9145`（mrfakename）、構造は Hugging Face Transformers の Wav2Vec2-BERT | MIT（Transformers は Apache-2.0） | copyright (c) mrfakename。`letters.txt` の先頭、`packaging/licenses/w2v-bert-lyrics.LICENSE` |

同期の音素変換は Swiftify 自身の `b3b0c7d` を再利用した（`ai/src/speech.rs`）。

## 5. リンクするライブラリとランタイム

「同梱」はリリース用の tarball・zip・dmg にライブラリ本体を入れるもの。ディストリビューションのパッケージ（Arch・RPM）はシステムのライブラリを使う。

| 名前 | 用途 | ライセンス | 結合の仕方 | 著作権表示 | 出典 | ライセンス文 |
| --- | --- | --- | --- | --- | --- | --- |
| Qt 6.12.1（Core、Gui、Network、Concurrent、Qml、Quick、QuickControls2、DBus、Widgets、WebSockets） | UI と基盤 | LGPL-3.0（`qt.NOTICE.in` の表記） | 動的リンク。リリース版は同梱し、差し替え可能 | The Qt Company Ltd. and other contributors | [qt.io](https://www.qt.io)（入手先とソースの案内は `qt.NOTICE.in`） | `packaging/licenses/qt.LICENSE`、`qt.NOTICE.in` |
| Qt Shader Tools（`qsb`） | ビルド時にシェーダーを変換する | Qt の表記に従う（未確認） | ビルド時のみ。アプリにはリンクしない | The Qt Company Ltd. | 同上 | — |
| QCoro（0.10 以上。Windows は `98f23d8`） | Qt のコルーチン | MIT | Linux・Windows は動的リンクで同梱、macOS は静的リンク | Copyright (c) 2022 Daniel Vrátil | [qcoro/qcoro](https://github.com/qcoro/qcoro) | `packaging/licenses/qcoro.LICENSE` |
| QtKeychain 0.17.0 | Spotify の資格情報の保管（ENABLE_SPOTIFY 時） | BSD-3-Clause | Linux・Windows は動的リンクで同梱、macOS は静的リンク | Copyright (C) 2011-2015 Frank Osterfeld、2016 Mathias Hasselmann、2018 François Revol、2026 Nils Schimmelmann | [frankosterfeld/qtkeychain](https://github.com/frankosterfeld/qtkeychain) | `packaging/licenses/qtkeychain.LICENSE` |
| libsecret | YouTube Music の資格情報の保管（Linux） | LGPL-2.1-or-later | 動的リンク。システムのものを使う（tarball も実行するマシンのものが必要） | GNOME の libsecret の作者 | [GNOME/libsecret](https://gitlab.gnome.org/GNOME/libsecret) | — |
| libpulse（PulseAudio/PipeWire 互換層） | 出力デバイスの切り替え（Linux） | LGPL-2.1-or-later | 動的リンク。システムのもの（tarball からは削除する） | PulseAudio の作者 | [pulseaudio](https://www.freedesktop.org/wiki/Software/PulseAudio/) | — |
| ALSA（alsa-lib） | 音声出力（Linux、cpal 経由） | LGPL-2.1-or-later | 動的リンク | ALSA の作者 | [alsa-project.org](https://www.alsa-project.org) | — |
| OpenSSL | Spotify 有効時の TLS（Linux）。Qt の TLS プラグイン `libqopensslbackend` | Apache-2.0（3.x） | 動的リンク。tarball に libssl 本体が入るかは未確認 | The OpenSSL Project Authors | [openssl.org](https://www.openssl.org) | — |
| AWS-LC（aws-lc-sys 0.47.0 に同梱） | YouTube Music の TLS | ISC、Apache-2.0、MIT、BSD-3-Clause の組み合わせ（クレートの宣言） | 静的リンク（`AWS_LC_SYS_USE_SYSTEM=0`） | Amazon.com, Inc. ほか（`rust-crates.LICENSE`） | [aws/aws-lc-rs](https://github.com/aws/aws-lc-rs) | `rust-crates.LICENSE` |
| QuickJS（rquickjs-sys 0.15.0 に同梱） | プレーヤースクリプトの実行 | MIT | 静的リンク | Copyright (c) 2017-2026 Fabrice Bellard、2017-2024 Charlie Gordon、2023-2026 Ben Noordhuis、2023-2026 Saúl Ibarra Corretgé | [quickjs-ng](https://github.com/quickjs-ng/quickjs)（rquickjs が同梱する版） | `QUICKJS-LICENSE.txt` |
| llama.cpp・ggml（llama-cpp-sys-2 0.1.161 に同梱） | 翻訳とタイミングの推論 | MIT | `swiftify-ai` に静的リンク | Copyright (c) 2023-2026 The ggml authors | [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | `llama.cpp.LICENSE` |
| Vulkan ローダー（libvulkan） | AI の GPU 実行（Linux） | Apache-2.0 | 動的リンク。システムのものを使い、tarball は Khronos のヘッダーの copyright だけを同梱 | The Khronos Group Inc. ほか | [KhronosGroup/Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader) | `tifa-runtime/` の copyright ファイル |
| ONNX Runtime 1.32.0 | TIFA（日本語歌唱の境界補正）の推論。任意の補助プログラム `swiftify-tifa` | MIT | 動的リンク。Linux の tarball に同梱 | Copyright (c) Microsoft Corporation | [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime) | `tifa-runtime/onnxruntime.LICENSE`、`ThirdPartyNotices.txt` |
| libarchive | 同上（モデルの展開） | BSD-2-Clause が中心（ファイルにより異なる） | 動的リンク。tarball に同梱 | Tim Kientzle ほか | [libarchive.org](https://www.libarchive.org) | ディストリビューションの copyright ファイル（`tifa-runtime/`） |
| FFmpeg の libswresample・libavutil（5.1 以上） | 同上（リサンプル） | LGPL-2.1-or-later（ビルド設定により GPL）。`--enable-nonfree` の版は同梱を拒否する | 動的リンク。tarball に同梱 | FFmpeg の開発者 | [ffmpeg.org](https://ffmpeg.org) | `ai-runtime.txt` に license と configure を記録、copyright ファイル |
| MSVC ランタイム（MSVC ビルドの Windows zip） | C++ ランタイム | Microsoft Visual C++ 再頒布可能パッケージの条件 | 同梱 | Microsoft Corporation | [Microsoft](https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files) | — |
| MinGW の libstdc++・libgcc・winpthreads（MinGW ビルドの Windows zip） | C++ ランタイム | libstdc++・libgcc は GPL-3.0 と GCC Runtime Library Exception、winpthreads は MIT 系（未確認） | 同梱 | Free Software Foundation ほか | [gcc.gnu.org](https://gcc.gnu.org)、[mingw-w64](https://www.mingw-w64.org) | — |
| Apple のフレームワーク（AppKit、MediaPlayer、QuartzCore、AudioToolbox、CoreAudio、Security ほか） | macOS・iPadOS の機能 | Apple の OS の一部 | システムのもの | Apple Inc. | — | — |
| Windows の API（WASAPI、DWM、COM など） | Windows の機能 | Windows の一部 | システムのもの | Microsoft Corporation | — | — |
| Rust の標準ライブラリ | Rust のコード全般 | MIT OR Apache-2.0 | 静的リンク | The Rust Project Developers | [rust-lang/rust](https://github.com/rust-lang/rust) | — |

使わないもの: libmpv は現在のツリーで使っていない（`docs/` の比較記録に名前があるだけ）。Spotify Soloist と Firefox は利用者が別に入れるプログラムで、同梱しない。

## 6. フォント・アイコン・画像

| 名前 | 用途 | ライセンス | 著作権表示 | 出典 | ライセンス文 |
| --- | --- | --- | --- | --- | --- |
| Material Symbols Rounded（可変フォント） | UI のアイコン。ビルド時にダウンロードして同梱 | Apache-2.0 | Google LLC | [google/material-design-icons `737e332`](https://github.com/google/material-design-icons/tree/737e3324305806514d7909874fa1818ae1808232/variablefont) | `packaging/licenses/material-symbols.LICENSE` |
| Google Sans Flex（可変フォント） | UI の文字。ビルド時にダウンロードして同梱 | OFL-1.1 | Google LLC（`OFL.txt` に記載） | [google/fonts `a0e3dbc` の `ofl/googlesansflex`](https://github.com/google/fonts/tree/a0e3dbcdc3a3ecfafff3f071159ae0221628922d/ofl/googlesansflex) | `GoogleSansFlex-OFL.txt`（フォントと同じフォルダー） |
| Material Audio のアイコン（`packaging/icons/material-audio/`、`resources/material-audio-alternate.png`、iPad の `AppIcon`・`PulseDark` など） | アプリのアイコン | GPL-3.0-or-later（本体と同じ扱い。別の表示はない） | kazaminosuke（2026-12-14、`93287bf`・`ad1bca6`） | このリポジトリ | `LICENSE` |
| Swiftify の旧アイコン・`resources/cameo.png`・`assets/*.png`（README のスクリーンショット） | 旧アイコン、画面の画像 | GPL-3.0-or-later（本体と同じ扱い。別の表示はない） | shred0s（上流の初期コミット） | swiftify-org/swiftify | `LICENSE` |

アイコンの元絵がどのように作られたか（生成ツールや素材の有無）は、リポジトリの記録からは確認できなかった。

## 7. AI モデルとデータ

モデルの重みは配布物に含めない。利用者が選んだものを配布元から取得する（`src/ai/AiModels.cpp` でリビジョンとハッシュを固定）。詳細は [docs/ai-features.md](docs/ai-features.md#モデル)。

| モデル・データ | 用途 | ライセンス | 作成者 | 出典 | 同梱 |
| --- | --- | --- | --- | --- | --- |
| Hy-MT3 1.8B（Q4_K_M） | 翻訳（軽量） | Apache-2.0 | Tencent | [tencent/Hy-MT3-1.8B-GGUF](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF) | しない |
| Hy-MT3 7B（Q4_K_M） | 翻訳（高精度） | Apache-2.0 | Tencent | [tencent/Hy-MT3-7B-GGUF](https://huggingface.co/tencent/Hy-MT3-7B-GGUF) | しない |
| w2v-BERT 2.0 Music Lyrics（ONNX FP16） | 歌詞のタイミング（全言語） | MIT | mrfakename（ONNX 化は aurare） | [aurare/w2v-bert-music-lyrics-ctc-onnx](https://huggingface.co/aurare/w2v-bert-music-lyrics-ctc-onnx) | しない（語彙と小さな重み `letters.txt`・`ear.bin` だけ同梱、[4 節](#4-移植翻案したコード)） |
| Japanese HuBERT v4（Q4） | 日本語の音素（CPU） | Apache-2.0 | air-air | [air-air/japanese-hubert-base-phoneme-ctc-v4-ONNX `a36617c`](https://huggingface.co/air-air/japanese-hubert-base-phoneme-ctc-v4-ONNX/tree/a36617c5fbf7cfde02caa067716961c03cf4d87e) | しない |
| MMS 300M forced aligner（Q8） | ラテン文字とローマ字読み（CPU） | CC BY-NC 4.0（非営利のみ。設定画面に表示） | romara-labs（元は Meta の MMS） | [romara-labs/mms-300m-1130-forced-aligner-ONNX `f515b91`](https://huggingface.co/romara-labs/mms-300m-1130-forced-aligner-ONNX/tree/f515b917cf1f4f14d12a4768940cd8b4eb3e2119) | しない |
| TIFA 1.0-ST（ONNX、試験機能） | 日本語歌唱の境界補正 | CC BY-NC-SA 4.0（非営利のみ） | [docs/tifa-singing.md](docs/tifa-singing.md) を参照 | [docs/singing-boundary-candidates.md](docs/singing-boundary-candidates.md) | しない |
| mecab-ipadic 2.7.0-20070801 | 日本語の読み | NAIST・ICOT の条件 | 奈良先端科学技術大学院大学、ICOT | Lindera 経由 | する（`swiftify-ai` に内蔵） |
| OpenCC の字体表（改変） | 字体の補正 | Apache-2.0 | Carbo Kuo and contributors | [BYVoid/OpenCC](https://github.com/BYVoid/OpenCC) | する（`ai/data/kanji.txt`） |

## 8. Rust クレート

`Cargo.lock` で固定したクレートの一覧。ライセンスは各クレートの `Cargo.toml` の宣言で、著作権表示とライセンス文の全文は配布物の `share/licenses/swiftify/` に入る [`packaging/licenses/rust-crates.LICENSE`](packaging/licenses/rust-crates.LICENSE)（本体）と [`packaging/licenses/ai-crates.LICENSE`](packaging/licenses/ai-crates.LICENSE)（`swiftify-ai`）にある。2026-12-17 に `cargo about` で作り直し、どちらも収録しているクレートの一覧がコミット済みのファイルと一致することを確かめた。

- 本体（`spotify-core`、`native-audio` を含む。`capi,spotify` 機能）: 370件
- `swiftify-ai`（`vulkan` 機能）: 107件
- 重複を除いた合計: 418件（名前と版の組）

ライセンスごとの件数（重複を除く）:

| ライセンスの宣言 | 件数 |
| --- | --- |
| `MIT OR Apache-2.0`（`Apache-2.0 OR MIT` を含む） | 252 |
| `MIT` | 81 |
| `MPL-2.0`（Symphonia 0.5.5・0.6.1 の各クレート、symphonia-opus など） | 23 |
| `Unicode-3.0`（ICU4X の各クレート） | 18 |
| `Zlib OR Apache-2.0 OR MIT` ほか Zlib を選べるもの | 8 |
| `Unlicense OR MIT` | 7 |
| `Zlib` | 5 |
| `Apache-2.0` | 4 |
| `Apache-2.0 OR ISC OR MIT` | 3 |
| `ISC`（rustls-webpki、untrusted） | 2 |
| `BSD-2-Clause OR Apache-2.0 OR MIT` ほか | 3 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 2 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 2 |
| `MIT OR BSD-3-Clause`（if-addrs） | 1 |
| `LGPL-3.0-or-later OR MPL-2.0`（priority-queue 2.7.0） | 1 |
| `ISC AND (Apache-2.0 OR ISC) AND …`（aws-lc-sys） | 1 |
| `ISC AND (Apache-2.0 OR ISC)`（aws-lc-rs） | 1 |
| `BSD-3-Clause`（subtle） | 1 |
| `Apache-2.0 OR BSL-1.0`（ryu） | 1 |
| `0BSD OR MIT OR Apache-2.0`（adler2） | 1 |
| `(Apache-2.0 OR MIT) AND BSD-3-Clause`（encoding_rs） | 1 |

GPL のみ、または AGPL のクレートはない。RTen 0.28.0（MIT / Apache-2.0）は `swiftify-ai` の推論に使う。

直接の依存は表で「**直接**」と用途を書いた。それ以外は直接の依存が使うもの。

<details>
<summary>本体のクレート（370件）</summary>

| クレート | 版 | ライセンス | 用途 | 出典 | 作者（Cargo.toml の authors） |
| --- | --- | --- | --- | --- | --- |
| `aws-lc-rs` | 1.19.0 | `ISC AND (Apache-2.0 OR ISC)` | **直接**：YouTube Music の TLS（暗号） | [github.com/aws/aws-lc-rs](https://github.com/aws/aws-lc-rs) | AWS-LibCrypto |
| `base64` | 0.23.1 | `MIT OR Apache-2.0` | **直接**：YouTube Music 通信のデータ変換 | [github.com/marshallpierce/rust-base64](https://github.com/marshallpierce/rust-base64) | Marshall Pierce |
| `env_logger` | 0.11.11 | `MIT OR Apache-2.0` | **直接**：ログ出力 | [github.com/rust-cli/env_logger](https://github.com/rust-cli/env_logger) | — |
| `flate2` | 1.1.11 | `MIT OR Apache-2.0` | **直接**：圧縮データの展開 | [github.com/rust-lang/flate2-rs](https://github.com/rust-lang/flate2-rs) | Alex Crichton, Josh Triplett |
| `futures-util` | 0.3.34 | `MIT OR Apache-2.0` | **直接**：非同期処理 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `http` | 1.5.0 | `MIT OR Apache-2.0` | **直接**：Spotify プレイリスト取得の HTTP 型 | [github.com/hyperium/http](https://github.com/hyperium/http) | Alex Crichton, Carl Lerche, Sean McArthur |
| `httpdate` | 1.0.3 | `MIT OR Apache-2.0` | **直接**：HTTP の日付解釈 | [github.com/pyfisch/httpdate](https://github.com/pyfisch/httpdate) | Pyfisch |
| `libc` | 0.2.191 | `MIT OR Apache-2.0` | **直接**：OS の C API | [github.com/rust-lang/libc](https://github.com/rust-lang/libc) | — |
| `librespot` | 0.8.0 | `MIT` | **直接**：Spotify の再生（ENABLE_SPOTIFY 時） | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Librespot Org |
| `lofty` | 0.25.5 | `MIT OR Apache-2.0` | **直接**：ローカル曲のタグ・カバーの読み書き | [github.com/Serial-ATA/lofty-rs](https://github.com/Serial-ATA/lofty-rs) | Serial |
| `protobuf` | 3.7.2 | `MIT` | **直接**：Spotify のプロトコル | [github.com/stepancheg/rust-protobuf/](https://github.com/stepancheg/rust-protobuf/) | Stepan Koltsov |
| `quick-xml` | 0.42.0 | `MIT` | **直接**：TTML 歌詞などの XML 解析 | [github.com/tafia/quick-xml](https://github.com/tafia/quick-xml) | — |
| `regex` | 1.13.2 | `MIT OR Apache-2.0` | **直接**：正規表現 | [github.com/rust-lang/regex](https://github.com/rust-lang/regex) | The Rust Project Developers, Andrew Gallant |
| `reqwest` | 0.13.5 | `MIT OR Apache-2.0` | **直接**：HTTP クライアント | [github.com/seanmonstar/reqwest](https://github.com/seanmonstar/reqwest) | Sean McArthur |
| `rodio` | 0.21.1 | `MIT OR Apache-2.0` | **直接**：音声の出力とリサンプル | [github.com/RustAudio/rodio](https://github.com/RustAudio/rodio) | — |
| `rquickjs` | 0.15.0 | `MIT` | **直接**：YouTube プレーヤースクリプトの実行（QuickJS を内蔵） | [github.com/DelSkayn/rquickjs](https://github.com/DelSkayn/rquickjs) | Mees Delzenne, K. |
| `rtrb` | 0.4.1 | `MIT OR Apache-2.0` | **直接**：音声スレッド間のリングバッファ | [github.com/mgeier/rtrb](https://github.com/mgeier/rtrb) | Stjepan Glavina, Matthias Geier |
| `rustfft` | 6.4.1 | `MIT OR Apache-2.0` | **直接**：FFT（波形・テンポ解析、DSP） | [github.com/ejmahler/RustFFT](https://github.com/ejmahler/RustFFT) | Allen Welkie, Elliott Mahler |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | **直接**：シリアライズ | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | **直接**：JSON | [github.com/serde-rs/json](https://github.com/serde-rs/json) | — |
| `sha1` | 0.11.0 | `MIT OR Apache-2.0` | **直接**：ハッシュ | [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | RustCrypto Developers |
| `sha2` | 0.11.3 | `MIT OR Apache-2.0` | **直接**：ハッシュ | [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | RustCrypto Developers |
| `symphonia` | 0.6.1 | `MPL-2.0` | **直接**：音声ファイルのデコード | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-format-mkv` | 0.6.1 | `MPL-2.0` | **直接**：MKV/WebM の分離（改変版を vendor に同梱） | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Dariusz Niedoba, Philip Deljanov |
| `symphonia-opus` | 0.1.3 | `MPL-2.0` | **直接**：Opus のデコード | [github.com/jiztastamablastamarang/symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus) | Yevhen Bilyk |
| `tempfile` | 3.27.0 | `MIT OR Apache-2.0` | **直接**：一時ファイル | [github.com/Stebalien/tempfile](https://github.com/Stebalien/tempfile) | Steven Allen, The Rust Project Developers, Ashley Mannix ほか |
| `tokio` | 1.54.1 | `MIT` | **直接**：非同期ランタイム | [github.com/tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Tokio Contributors |
| `windows` | 0.54.0 | `MIT OR Apache-2.0` | **直接**：Windows API（Windows のみ） | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `ytmapi-rs` | 0.3.4 | `MIT` | **直接**：YouTube Music カタログの型とパーサー（git 固定） | [github.com/nick42d/youtui](https://github.com/nick42d/youtui) | nick42d |
| `adler2` | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | 間接依存 | [github.com/oyvindln/adler2](https://github.com/oyvindln/adler2) | Jonas Schievink, oyvindln |
| `aes` | 0.8.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/block-ciphers](https://github.com/RustCrypto/block-ciphers) | RustCrypto Developers |
| `aho-corasick` | 1.1.5 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/aho-corasick](https://github.com/BurntSushi/aho-corasick) | Andrew Gallant |
| `allocator-api2` | 0.2.22 | `MIT OR Apache-2.0` | 間接依存 | [github.com/zakarumych/allocator-api2](https://github.com/zakarumych/allocator-api2) | Zakarum |
| `alsa` | 0.9.1 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/diwic/alsa-rs](https://github.com/diwic/alsa-rs) | David Henningsson |
| `alsa-sys` | 0.3.1 | `MIT` | 間接依存 | [github.com/diwic/alsa-sys](https://github.com/diwic/alsa-sys) | Pierre Krieger, David Henningsson |
| `anstream` | 1.0.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `anstyle` | 1.0.15 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `anstyle-parse` | 1.0.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `anstyle-query` | 1.1.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `anstyle-wincon` | 3.0.12 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `arrayvec` | 0.7.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/bluss/arrayvec](https://github.com/bluss/arrayvec) | bluss |
| `async-compression` | 0.4.54 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Nullus157/async-compression](https://github.com/Nullus157/async-compression) | Wim Looman, Allen Bui |
| `async-trait` | 0.1.92 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/async-trait](https://github.com/dtolnay/async-trait) | David Tolnay |
| `atomic-waker` | 1.1.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/smol-rs/atomic-waker](https://github.com/smol-rs/atomic-waker) | Stjepan Glavina, Contributors to futures-rs |
| `aws-lc-sys` | 0.47.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | 間接依存 | [github.com/aws/aws-lc-rs](https://github.com/aws/aws-lc-rs) | AWS-LC |
| `base64` | 0.22.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/marshallpierce/rust-base64](https://github.com/marshallpierce/rust-base64) | Marshall Pierce |
| `bitflags` | 1.3.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/bitflags/bitflags](https://github.com/bitflags/bitflags) | The Rust Project Developers |
| `bitflags` | 2.13.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/bitflags/bitflags](https://github.com/bitflags/bitflags) | The Rust Project Developers |
| `block-buffer` | 0.10.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `block-buffer` | 0.12.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `bytemuck` | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/Lokathor/bytemuck](https://github.com/Lokathor/bytemuck) | Lokathor |
| `byteorder` | 1.5.1 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/byteorder](https://github.com/BurntSushi/byteorder) | Andrew Gallant |
| `bytes` | 1.12.2 | `MIT` | 間接依存 | [github.com/tokio-rs/bytes](https://github.com/tokio-rs/bytes) | Carl Lerche, Sean McArthur |
| `cfg-if` | 1.0.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/cfg-if](https://github.com/rust-lang/cfg-if) | Alex Crichton |
| `chacha20` | 0.10.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/stream-ciphers](https://github.com/RustCrypto/stream-ciphers) | RustCrypto Developers |
| `chrono` | 0.4.45 | `MIT OR Apache-2.0` | 間接依存 | [github.com/chronotope/chrono](https://github.com/chronotope/chrono) | — |
| `cipher` | 0.4.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `cmov` | 0.5.4 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `colorchoice` | 1.0.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/anstyle](https://github.com/rust-cli/anstyle) | — |
| `compression-codecs` | 0.4.49 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Nullus157/async-compression](https://github.com/Nullus157/async-compression) | Wim Looman, Allen Bui |
| `compression-core` | 0.4.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Nullus157/async-compression](https://github.com/Nullus157/async-compression) | Wim Looman, Allen Bui |
| `const-oid` | 0.10.3 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/formats](https://github.com/RustCrypto/formats) | RustCrypto Developers |
| `const-oid` | 0.9.6 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/formats/tree/master/const-oid](https://github.com/RustCrypto/formats/tree/master/const-oid) | RustCrypto Developers |
| `const_format` | 0.2.37 | `Zlib` | 間接依存 | [github.com/rodrimati1992/const_format_crates/](https://github.com/rodrimati1992/const_format_crates/) | rodrimati1992 |
| `const_format_proc_macros` | 0.2.37 | `Zlib` | 間接依存 | [github.com/rodrimati1992/const_format_crates/](https://github.com/rodrimati1992/const_format_crates/) | rodrimati1992 |
| `core-foundation` | 0.10.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/core-foundation-rs](https://github.com/servo/core-foundation-rs) | The Servo Project Developers |
| `core-foundation-sys` | 0.8.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/core-foundation-rs](https://github.com/servo/core-foundation-rs) | The Servo Project Developers |
| `core_detect` | 1.0.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/thomcc/core_detect](https://github.com/thomcc/core_detect) | Thom Chiovoloni |
| `coreaudio-rs` | 0.13.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustAudio/coreaudio-rs](https://github.com/RustAudio/coreaudio-rs) | mitchmindtree, yupferris |
| `cpal` | 0.16.0 | `Apache-2.0` | 間接依存 | [github.com/rustaudio/cpal](https://github.com/rustaudio/cpal) | — |
| `cpubits` | 0.1.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `cpufeatures` | 0.2.17 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `cpufeatures` | 0.3.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `crc32fast` | 1.5.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/srijs/rust-crc32fast](https://github.com/srijs/rust-crc32fast) | Sam Rijs, Alex Crichton |
| `crypto-bigint` | 0.7.12 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/crypto-bigint](https://github.com/RustCrypto/crypto-bigint) | RustCrypto Developers |
| `crypto-common` | 0.1.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `crypto-common` | 0.2.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `crypto-primes` | 0.7.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/entropyxyz/crypto-primes](https://github.com/entropyxyz/crypto-primes) | — |
| `ctr` | 0.9.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/block-modes](https://github.com/RustCrypto/block-modes) | RustCrypto Developers |
| `ctutils` | 0.4.9 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `dasp_sample` | 0.11.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rustaudio/sample](https://github.com/rustaudio/sample) | mitchmindtree |
| `data-encoding` | 2.11.1 | `MIT` | 間接依存 | [github.com/ia0/data-encoding](https://github.com/ia0/data-encoding) | — |
| `deranged` | 0.5.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/jhpratt/deranged](https://github.com/jhpratt/deranged) | Jacob Pratt |
| `digest` | 0.10.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `digest` | 0.11.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `displaydoc` | 0.2.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/yaahc/displaydoc](https://github.com/yaahc/displaydoc) | Jane Lusby |
| `either` | 1.19.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rayon-rs/either](https://github.com/rayon-rs/either) | — |
| `encoding_rs` | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | 間接依存 | [github.com/hsivonen/encoding_rs](https://github.com/hsivonen/encoding_rs) | Henri Sivonen |
| `env_filter` | 2.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-cli/env_logger](https://github.com/rust-cli/env_logger) | — |
| `equivalent` | 1.0.3 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/indexmap-rs/equivalent](https://github.com/indexmap-rs/equivalent) | — |
| `errno` | 0.3.15 | `MIT OR Apache-2.0` | 間接依存 | [github.com/lambda-fairy/rust-errno](https://github.com/lambda-fairy/rust-errno) | Chris Wong, Dan Gohman |
| `extended` | 0.1.0 | `MIT` | 間接依存 | [github.com/depp/extended-rs](https://github.com/depp/extended-rs) | Dietrich Epp |
| `fastrand` | 2.5.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/smol-rs/fastrand](https://github.com/smol-rs/fastrand) | Stjepan Glavina |
| `fnv` | 1.0.7 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/servo/rust-fnv](https://github.com/servo/rust-fnv) | Alex Crichton |
| `foldhash` | 0.2.0 | `Zlib` | 間接依存 | [github.com/orlp/foldhash](https://github.com/orlp/foldhash) | Orson Peters |
| `foreign-types` | 0.3.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/sfackler/foreign-types](https://github.com/sfackler/foreign-types) | Steven Fackler |
| `foreign-types-shared` | 0.1.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/sfackler/foreign-types](https://github.com/sfackler/foreign-types) | Steven Fackler |
| `form_urlencoded` | 1.2.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url](https://github.com/servo/rust-url) | The rust-url developers |
| `futures` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-channel` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-core` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-executor` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-io` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-macro` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-sink` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-task` | 0.3.34 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | — |
| `futures-timer` | 3.0.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/async-rs/futures-timer](https://github.com/async-rs/futures-timer) | Alex Crichton |
| `generic-array` | 0.14.7 | `MIT` | 間接依存 | [github.com/fizyk20/generic-array](https://github.com/fizyk20/generic-array) | Bartłomiej Kamiński, Aaron Trent |
| `getopts` | 0.2.24 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/getopts](https://github.com/rust-lang/getopts) | The Rust Project Developers |
| `getrandom` | 0.2.17 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/getrandom](https://github.com/rust-random/getrandom) | The Rand Project Developers |
| `getrandom` | 0.3.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/getrandom](https://github.com/rust-random/getrandom) | The Rand Project Developers |
| `getrandom` | 0.4.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/getrandom](https://github.com/rust-random/getrandom) | The Rand Project Developers |
| `governor` | 0.10.4 | `MIT` | 間接依存 | [github.com/boinkor-net/governor](https://github.com/boinkor-net/governor) | Andreas Fuchs |
| `h2` | 0.4.21 | `MIT` | 間接依存 | [github.com/hyperium/h2](https://github.com/hyperium/h2) | Carl Lerche, Sean McArthur |
| `hashbrown` | 0.16.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/hashbrown](https://github.com/rust-lang/hashbrown) | Amanieu d'Antras |
| `hashbrown` | 0.17.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/hashbrown](https://github.com/rust-lang/hashbrown) | — |
| `headers` | 0.4.2 | `MIT` | 間接依存 | [github.com/hyperium/headers](https://github.com/hyperium/headers) | Sean McArthur |
| `headers-core` | 0.3.0 | `MIT` | 間接依存 | [github.com/hyperium/headers](https://github.com/hyperium/headers) | Sean McArthur |
| `hmac` | 0.12.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/MACs](https://github.com/RustCrypto/MACs) | RustCrypto Developers |
| `hmac` | 0.13.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/MACs](https://github.com/RustCrypto/MACs) | RustCrypto Developers |
| `hostname` | 0.4.2 | `MIT` | 間接依存 | [github.com/djc/hostname](https://github.com/djc/hostname) | — |
| `http-body` | 1.1.0 | `MIT` | 間接依存 | [github.com/hyperium/http-body](https://github.com/hyperium/http-body) | Carl Lerche, Lucio Franco, Sean McArthur |
| `http-body-util` | 0.1.5 | `MIT` | 間接依存 | [github.com/hyperium/http-body](https://github.com/hyperium/http-body) | Carl Lerche, Lucio Franco, Sean McArthur |
| `httparse` | 1.10.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/seanmonstar/httparse](https://github.com/seanmonstar/httparse) | Sean McArthur |
| `hybrid-array` | 0.4.16 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/hybrid-array](https://github.com/RustCrypto/hybrid-array) | RustCrypto Developers |
| `hyper` | 1.13.1 | `MIT` | 間接依存 | [github.com/hyperium/hyper](https://github.com/hyperium/hyper) | Sean McArthur |
| `hyper-proxy2` | 0.1.0 | `MIT` | 間接依存 | [github.com/siketyan/hyper-proxy2](https://github.com/siketyan/hyper-proxy2) | Natsuki Ikeguchi |
| `hyper-rustls` | 0.27.10 | `Apache-2.0 OR ISC OR MIT` | 間接依存 | [github.com/rustls/hyper-rustls](https://github.com/rustls/hyper-rustls) | — |
| `hyper-tls` | 0.6.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/hyperium/hyper-tls](https://github.com/hyperium/hyper-tls) | Sean McArthur |
| `hyper-util` | 0.1.22 | `MIT` | 間接依存 | [github.com/hyperium/hyper-util](https://github.com/hyperium/hyper-util) | Sean McArthur |
| `iana-time-zone` | 0.1.65 | `MIT OR Apache-2.0` | 間接依存 | [github.com/strawlab/iana-time-zone](https://github.com/strawlab/iana-time-zone) | Andrew Straw, René Kijewski, Ryan Lopopolo |
| `icu_collections` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_locale_core` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_normalizer` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_normalizer_data` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_properties` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_properties_data` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_provider` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `idna` | 1.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url/](https://github.com/servo/rust-url/) | The rust-url developers |
| `idna_adapter` | 1.2.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/idna_adapter](https://github.com/hsivonen/idna_adapter) | The rust-url developers |
| `if-addrs` | 0.14.0 | `MIT OR BSD-3-Clause` | 間接依存 | [github.com/messense/if-addrs](https://github.com/messense/if-addrs) | MaidSafe Developers, Messense Lv |
| `indexmap` | 2.14.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/indexmap-rs/indexmap](https://github.com/indexmap-rs/indexmap) | — |
| `inout` | 0.1.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | RustCrypto Developers |
| `ipnet` | 2.12.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/krisprice/ipnet](https://github.com/krisprice/ipnet) | Kris Price |
| `is-docker` | 0.2.0 | `MIT` | 間接依存 | [github.com/TheLarkInn/is-docker](https://github.com/TheLarkInn/is-docker) | Sean Larkin |
| `is-wsl` | 0.4.0 | `MIT` | 間接依存 | [github.com/TheLarkInn/is-wsl](https://github.com/TheLarkInn/is-wsl) | Sean Larkin |
| `is_terminal_polyfill` | 1.70.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/polyfill-rs/is_terminal_polyfill](https://github.com/polyfill-rs/is_terminal_polyfill) | — |
| `itertools` | 0.14.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-itertools/itertools](https://github.com/rust-itertools/itertools) | bluss |
| `itoa` | 1.0.19 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/itoa](https://github.com/dtolnay/itoa) | David Tolnay |
| `jiff` | 0.2.46 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/jiff](https://github.com/BurntSushi/jiff) | Andrew Gallant |
| `jiff-core` | 0.1.8 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/jiff](https://github.com/BurntSushi/jiff) | Andrew Gallant |
| `json-crawler` | 0.1.1 | `MIT` | 間接依存 | [github.com/nick42d/youtui](https://github.com/nick42d/youtui) | nick42d |
| `konst` | 0.2.20 | `Zlib` | 間接依存 | [github.com/rodrimati1992/konst/](https://github.com/rodrimati1992/konst/) | rodrimati1992 |
| `konst_macro_rules` | 0.2.19 | `Zlib` | 間接依存 | [github.com/rodrimati1992/konst/](https://github.com/rodrimati1992/konst/) | rodrimati1992 |
| `lazy_static` | 1.5.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang-nursery/lazy-static.rs](https://github.com/rust-lang-nursery/lazy-static.rs) | Marvin Löbel |
| `libm` | 0.2.16 | `MIT` | 間接依存 | [github.com/rust-lang/compiler-builtins](https://github.com/rust-lang/compiler-builtins) | Alex Crichton, Amanieu d'Antras, Jorge Aparicio ほか |
| `libmdns` | 0.10.1 | `MIT` | 間接依存 | [github.com/librespot-org/libmdns](https://github.com/librespot-org/libmdns) | Will Stott |
| `librespot-audio` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Lietar |
| `librespot-connect` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Lietar |
| `librespot-core` | 0.8.0 | `MIT` | 間接依存。Spotify のセッション（改変版を vendor に同梱） | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Lietar |
| `librespot-discovery` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Lietar |
| `librespot-metadata` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Lietar |
| `librespot-oauth` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Nick Steel |
| `librespot-playback` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Sasha Hilton |
| `librespot-protocol` | 0.8.0 | `MIT` | 間接依存 | [github.com/librespot-org/librespot](https://github.com/librespot-org/librespot) | Paul Liétar |
| `linux-raw-sys` | 0.12.1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 間接依存 | [github.com/sunfishcode/linux-raw-sys](https://github.com/sunfishcode/linux-raw-sys) | Dan Gohman |
| `litemap` | 0.8.3 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `lock_api` | 0.4.14 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Amanieu/parking_lot](https://github.com/Amanieu/parking_lot) | Amanieu d'Antras |
| `lofty_attr` | 0.13.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Serial-ATA/lofty-rs](https://github.com/Serial-ATA/lofty-rs) | Serial |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/log](https://github.com/rust-lang/log) | The Rust Project Developers |
| `mach2` | 0.4.3 | `BSD-2-Clause OR MIT OR Apache-2.0` | 間接依存 | [github.com/JohnTitor/mach2](https://github.com/JohnTitor/mach2) | — |
| `memchr` | 2.8.4 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/memchr](https://github.com/BurntSushi/memchr) | Andrew Gallant, bluss |
| `mime` | 0.3.18 | `MIT OR Apache-2.0` | 間接依存 | [github.com/hyperium/mime](https://github.com/hyperium/mime) | Sean McArthur |
| `miniz_oxide` | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | 間接依存 | [github.com/Frommi/miniz_oxide/tree/master/miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) | Frommi, oyvindln, Rich Geldreich richgel99@gmail.com |
| `mio` | 1.2.5 | `MIT` | 間接依存 | [github.com/tokio-rs/mio](https://github.com/tokio-rs/mio) | Carl Lerche, Thomas de Zeeuw, Tokio Contributors |
| `multimap` | 0.10.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/havarnov/multimap](https://github.com/havarnov/multimap) | Håvar Nøvik |
| `multiversion_no_op` | 1.0.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/multiversion_no_op](https://github.com/hsivonen/multiversion_no_op) | Henri Sivonen |
| `native-tls` | 0.2.18 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-native-tls/rust-native-tls](https://github.com/rust-native-tls/rust-native-tls) | Steven Fackler |
| `nonzero_ext` | 0.3.0 | `Apache-2.0` | 間接依存 | [github.com/antifuchs/nonzero_ext](https://github.com/antifuchs/nonzero_ext) | Andreas Fuchs |
| `ntapi` | 0.4.3 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/MSxDOS/ntapi](https://github.com/MSxDOS/ntapi) | MSxDOS |
| `num-bigint` | 0.4.8 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-bigint](https://github.com/rust-num/num-bigint) | The Rust Project Developers |
| `num-complex` | 0.4.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-complex](https://github.com/rust-num/num-complex) | The Rust Project Developers |
| `num-conv` | 0.2.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/jhpratt/num-conv](https://github.com/jhpratt/num-conv) | Jacob Pratt |
| `num-derive` | 0.4.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-derive](https://github.com/rust-num/num-derive) | The Rust Project Developers |
| `num-integer` | 0.1.47 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-integer](https://github.com/rust-num/num-integer) | The Rust Project Developers |
| `num-rational` | 0.4.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-rational](https://github.com/rust-num/num-rational) | The Rust Project Developers |
| `num-traits` | 0.2.19 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-num/num-traits](https://github.com/rust-num/num-traits) | The Rust Project Developers |
| `oauth2` | 5.0.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/ramosbugs/oauth2-rs](https://github.com/ramosbugs/oauth2-rs) | Alex Crichton, Florin Lipan, David A. Ramos |
| `objc2` | 0.6.5 | `MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Mads Marquart |
| `objc2-audio-toolbox` | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `objc2-core-audio` | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `objc2-core-audio-types` | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `objc2-core-foundation` | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `objc2-encode` | 4.1.0 | `MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Mads Marquart |
| `objc2-foundation` | 0.3.2 | `MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `objc2-io-kit` | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | — |
| `ogg_pager` | 0.8.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Serial-ATA/lofty-rs](https://github.com/Serial-ATA/lofty-rs) | Serial |
| `once_cell` | 1.21.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/matklad/once_cell](https://github.com/matklad/once_cell) | Aleksey Kladov |
| `once_cell_polyfill` | 1.70.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/polyfill-rs/once_cell_polyfill](https://github.com/polyfill-rs/once_cell_polyfill) | — |
| `open` | 5.4.5 | `MIT` | 間接依存 | [github.com/Byron/open-rs](https://github.com/Byron/open-rs) | Sebastian Thiel |
| `openssl` | 0.10.82 | `Apache-2.0` | 間接依存 | [github.com/rust-openssl/rust-openssl](https://github.com/rust-openssl/rust-openssl) | Steven Fackler |
| `openssl-macros` | 0.1.1 | `MIT OR Apache-2.0` | 間接依存 | [crates.io](https://crates.io/crates/openssl-macros/0.1.1) | — |
| `openssl-probe` | 0.2.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rustls/openssl-probe](https://github.com/rustls/openssl-probe) | Alex Crichton |
| `openssl-sys` | 0.9.118 | `MIT` | 間接依存 | [github.com/rust-openssl/rust-openssl](https://github.com/rust-openssl/rust-openssl) | Alex Crichton, Steven Fackler |
| `parking_lot` | 0.12.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Amanieu/parking_lot](https://github.com/Amanieu/parking_lot) | Amanieu d'Antras |
| `parking_lot_core` | 0.9.12 | `MIT OR Apache-2.0` | 間接依存 | [github.com/Amanieu/parking_lot](https://github.com/Amanieu/parking_lot) | Amanieu d'Antras |
| `paste` | 1.0.15 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/paste](https://github.com/dtolnay/paste) | David Tolnay |
| `pbkdf2` | 0.12.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/password-hashes/tree/master/pbkdf2](https://github.com/RustCrypto/password-hashes/tree/master/pbkdf2) | RustCrypto Developers |
| `percent-encoding` | 2.3.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url/](https://github.com/servo/rust-url/) | The rust-url developers |
| `pin-project-lite` | 0.2.19 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/taiki-e/pin-project-lite](https://github.com/taiki-e/pin-project-lite) | — |
| `portable-atomic` | 1.15.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/taiki-e/portable-atomic](https://github.com/taiki-e/portable-atomic) | — |
| `potential_utf` | 0.1.6 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `powerfmt` | 0.2.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/jhpratt/powerfmt](https://github.com/jhpratt/powerfmt) | Jacob Pratt |
| `ppv-lite86` | 0.2.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/cryptocorrosion/cryptocorrosion](https://github.com/cryptocorrosion/cryptocorrosion) | The CryptoCorrosion Contributors |
| `primal-check` | 0.3.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/huonw/primal](https://github.com/huonw/primal) | Huon Wilson |
| `priority-queue` | 2.7.0 | `LGPL-3.0-or-later OR MPL-2.0` | 間接依存 | [github.com/garro95/priority-queue](https://github.com/garro95/priority-queue) | Gianmarco Garrisi |
| `proc-macro2` | 1.0.107 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/proc-macro2](https://github.com/dtolnay/proc-macro2) | David Tolnay, Alex Crichton |
| `protobuf-json-mapping` | 3.7.2 | `MIT` | 間接依存 | [github.com/stepancheg/rust-protobuf/](https://github.com/stepancheg/rust-protobuf/) | Stepan Koltsov |
| `protobuf-support` | 3.7.2 | `MIT` | 間接依存 | [github.com/stepancheg/rust-protobuf/](https://github.com/stepancheg/rust-protobuf/) | Stepan Koltsov |
| `quote` | 1.0.47 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/quote](https://github.com/dtolnay/quote) | David Tolnay |
| `rand` | 0.10.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers |
| `rand` | 0.8.8 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers |
| `rand` | 0.9.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers |
| `rand_chacha` | 0.3.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers, The CryptoCorrosion Contributors |
| `rand_chacha` | 0.9.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers, The CryptoCorrosion Contributors |
| `rand_core` | 0.10.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand_core](https://github.com/rust-random/rand_core) | The Rand Project Developers |
| `rand_core` | 0.6.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers |
| `rand_core` | 0.9.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | The Rand Project Developers, The Rust Project Developers |
| `rand_distr` | 0.5.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-random/rand_distr](https://github.com/rust-random/rand_distr) | The Rand Project Developers |
| `regex-automata` | 0.4.19 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/regex](https://github.com/rust-lang/regex) | The Rust Project Developers, Andrew Gallant |
| `regex-lite` | 0.1.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/regex](https://github.com/rust-lang/regex) | The Rust Project Developers, Andrew Gallant |
| `regex-syntax` | 0.8.12 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/regex](https://github.com/rust-lang/regex) | The Rust Project Developers, Andrew Gallant |
| `reqwest` | 0.12.28 | `MIT OR Apache-2.0` | 間接依存 | [github.com/seanmonstar/reqwest](https://github.com/seanmonstar/reqwest) | Sean McArthur |
| `rquickjs-core` | 0.15.0 | `MIT` | 間接依存 | [github.com/DelSkayn/rquickjs](https://github.com/DelSkayn/rquickjs) | Mees Delzenne, K. |
| `rquickjs-sys` | 0.15.0 | `MIT` | 間接依存 | [github.com/DelSkayn/rquickjs](https://github.com/DelSkayn/rquickjs) | Mees Delzenne |
| `rsa` | 0.10.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/RSA](https://github.com/RustCrypto/RSA) | RustCrypto Developers, dignifiedquire |
| `rustix` | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 間接依存 | [github.com/bytecodealliance/rustix](https://github.com/bytecodealliance/rustix) | Dan Gohman, Jakub Konka |
| `rustls` | 0.23.48 | `Apache-2.0 OR ISC OR MIT` | 間接依存 | [github.com/rustls/rustls](https://github.com/rustls/rustls) | — |
| `rustls-native-certs` | 0.8.5 | `Apache-2.0 OR ISC OR MIT` | 間接依存 | [github.com/rustls/rustls-native-certs](https://github.com/rustls/rustls-native-certs) | — |
| `rustls-pki-types` | 1.16.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rustls/pki-types](https://github.com/rustls/pki-types) | — |
| `rustls-platform-verifier` | 0.7.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rustls/rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier) | — |
| `rustls-webpki` | 0.103.17 | `ISC` | 間接依存 | [github.com/rustls/webpki](https://github.com/rustls/webpki) | — |
| `ryu` | 1.0.23 | `Apache-2.0 OR BSL-1.0` | 間接依存 | [github.com/dtolnay/ryu](https://github.com/dtolnay/ryu) | David Tolnay |
| `schannel` | 0.1.31 | `MIT` | 間接依存 | [github.com/steffengy/schannel-rs](https://github.com/steffengy/schannel-rs) | Steven Fackler, Steffen Butzer |
| `scopeguard` | 1.2.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/bluss/scopeguard](https://github.com/bluss/scopeguard) | bluss |
| `security-framework` | 3.7.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/kornelski/rust-security-framework](https://github.com/kornelski/rust-security-framework) | Steven Fackler, Kornel |
| `security-framework-sys` | 2.17.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/kornelski/rust-security-framework](https://github.com/kornelski/rust-security-framework) | Steven Fackler, Kornel |
| `serde_core` | 1.0.230 | `MIT OR Apache-2.0` | 間接依存 | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `serde_derive` | 1.0.230 | `MIT OR Apache-2.0` | 間接依存 | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `serde_path_to_error` | 0.1.20 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/path-to-error](https://github.com/dtolnay/path-to-error) | David Tolnay |
| `serde_repr` | 0.1.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/serde-repr](https://github.com/dtolnay/serde-repr) | David Tolnay |
| `serde_urlencoded` | 0.7.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/nox/serde_urlencoded](https://github.com/nox/serde_urlencoded) | Anthony Ramine |
| `sha1` | 0.10.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | RustCrypto Developers |
| `sha2` | 0.10.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | RustCrypto Developers |
| `shannon` | 0.2.0 | `MIT` | 間接依存 | [crates.io](https://crates.io/crates/shannon/0.2.0) | Paul Liétar |
| `shell-words` | 1.1.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/tmiasko/shell-words](https://github.com/tmiasko/shell-words) | Tomasz Miąsko |
| `signal-hook-registry` | 1.4.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/vorner/signal-hook](https://github.com/vorner/signal-hook) | Michal 'vorner' Vaner, Masaki Hara |
| `signature` | 3.0.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/traits](https://github.com/RustCrypto/traits) | RustCrypto Developers |
| `simd-adler32` | 0.3.10 | `MIT` | 間接依存 | [github.com/mcountryman/simd-adler32](https://github.com/mcountryman/simd-adler32) | Marvin Countryman |
| `simdutf8` | 0.1.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rusticstuff/simdutf8](https://github.com/rusticstuff/simdutf8) | Hans Kratz |
| `slab` | 0.4.12 | `MIT` | 間接依存 | [github.com/tokio-rs/slab](https://github.com/tokio-rs/slab) | Carl Lerche |
| `smallvec` | 1.16.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/smallvec/smallvec](https://github.com/smallvec/smallvec) | The Servo Project Developers |
| `socket2` | 0.6.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/socket2](https://github.com/rust-lang/socket2) | Alex Crichton, Thomas de Zeeuw |
| `spinning_top` | 0.3.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-osdev/spinning_top](https://github.com/rust-osdev/spinning_top) | Philipp Oppermann |
| `stable_deref_trait` | 1.2.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/storyyeller/stable_deref_trait](https://github.com/storyyeller/stable_deref_trait) | Robert Grosse |
| `strength_reduce` | 0.2.4 | `MIT OR Apache-2.0` | 間接依存 | [http://github.com/ejmahler/strength_reduce](http://github.com/ejmahler/strength_reduce) | Elliott Mahler |
| `subtle` | 2.6.1 | `BSD-3-Clause` | 間接依存 | [github.com/dalek-cryptography/subtle](https://github.com/dalek-cryptography/subtle) | Isis Lovecruft, Henry de Valence |
| `symphonia` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-bundle-flac` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-bundle-flac` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-bundle-mp3` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-bundle-mp3` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-codec-aac` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov, Kostya Shishkov |
| `symphonia-codec-alac` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-codec-pcm` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-codec-vorbis` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-codec-vorbis` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-common` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-core` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-core` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-format-isomp4` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-format-ogg` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-format-ogg` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-format-riff` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov, dedobbin |
| `symphonia-metadata` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-metadata` | 0.6.1 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `symphonia-utils-xiph` | 0.5.5 | `MPL-2.0` | 間接依存 | [github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia) | Philip Deljanov |
| `syn` | 2.0.119 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/syn](https://github.com/dtolnay/syn) | David Tolnay |
| `syn` | 3.0.10 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/syn](https://github.com/dtolnay/syn) | David Tolnay |
| `sync_wrapper` | 1.0.3 | `Apache-2.0` | 間接依存 | [github.com/Actyx/sync_wrapper](https://github.com/Actyx/sync_wrapper) | Actyx AG |
| `synstructure` | 0.14.0 | `MIT` | 間接依存 | [github.com/mystor/synstructure](https://github.com/mystor/synstructure) | Nika Layzell |
| `sysinfo` | 0.36.1 | `MIT` | 間接依存 | [github.com/GuillaumeGomez/sysinfo](https://github.com/GuillaumeGomez/sysinfo) | Guillaume Gomez |
| `system-configuration` | 0.8.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/mullvad/system-configuration-rs](https://github.com/mullvad/system-configuration-rs) | Mullvad VPN |
| `system-configuration-sys` | 0.6.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/mullvad/system-configuration-rs](https://github.com/mullvad/system-configuration-rs) | Mullvad VPN |
| `thiserror` | 1.0.69 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `thiserror` | 2.0.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `thiserror-impl` | 1.0.69 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `thiserror-impl` | 2.0.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `time` | 0.3.55 | `MIT OR Apache-2.0` | 間接依存 | [github.com/time-rs/time](https://github.com/time-rs/time) | Jacob Pratt, Time contributors |
| `time-core` | 0.1.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/time-rs/time](https://github.com/time-rs/time) | Jacob Pratt, Time contributors |
| `tinystr` | 0.8.5 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `tokio-macros` | 2.7.2 | `MIT` | 間接依存 | [github.com/tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Tokio Contributors |
| `tokio-native-tls` | 0.3.1 | `MIT` | 間接依存 | [github.com/tokio-rs/tls](https://github.com/tokio-rs/tls) | Tokio Contributors |
| `tokio-rustls` | 0.26.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rustls/tokio-rustls](https://github.com/rustls/tokio-rustls) | — |
| `tokio-stream` | 0.1.19 | `MIT` | 間接依存 | [github.com/tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Tokio Contributors |
| `tokio-tungstenite` | 0.28.0 | `MIT` | 間接依存 | [github.com/snapview/tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) | Daniel Abramov, Alexey Galakhov |
| `tokio-util` | 0.7.20 | `MIT` | 間接依存 | [github.com/tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Tokio Contributors |
| `tower` | 0.5.3 | `MIT` | 間接依存 | [github.com/tower-rs/tower](https://github.com/tower-rs/tower) | Tower Maintainers |
| `tower-http` | 0.6.11 | `MIT` | 間接依存 | [github.com/tower-rs/tower-http](https://github.com/tower-rs/tower-http) | Tower Maintainers |
| `tower-layer` | 0.3.3 | `MIT` | 間接依存 | [github.com/tower-rs/tower](https://github.com/tower-rs/tower) | Tower Maintainers |
| `tower-service` | 0.3.3 | `MIT` | 間接依存 | [github.com/tower-rs/tower](https://github.com/tower-rs/tower) | Tower Maintainers |
| `tracing` | 0.1.44 | `MIT` | 間接依存 | [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Eliza Weisman, Tokio Contributors |
| `tracing-core` | 0.1.36 | `MIT` | 間接依存 | [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Tokio Contributors |
| `transpose` | 0.2.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/ejmahler/transpose](https://github.com/ejmahler/transpose) | Elliott Mahler |
| `try-lock` | 0.2.5 | `MIT` | 間接依存 | [github.com/seanmonstar/try-lock](https://github.com/seanmonstar/try-lock) | Sean McArthur |
| `tungstenite` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/snapview/tungstenite-rs](https://github.com/snapview/tungstenite-rs) | Alexey Galakhov, Daniel Abramov |
| `typenum` | 1.20.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/paholg/typenum](https://github.com/paholg/typenum) | — |
| `unicode-ident` | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | 間接依存 | [github.com/dtolnay/unicode-ident](https://github.com/dtolnay/unicode-ident) | David Tolnay |
| `unicode-width` | 0.2.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/unicode-rs/unicode-width](https://github.com/unicode-rs/unicode-width) | kwantam, Manish Goregaokar |
| `unicode-xid` | 0.2.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/unicode-rs/unicode-xid](https://github.com/unicode-rs/unicode-xid) | erick.tryzelaar, kwantam, Manish Goregaokar |
| `untrusted` | 0.9.0 | `ISC` | 間接依存 | [github.com/briansmith/untrusted](https://github.com/briansmith/untrusted) | Brian Smith |
| `url` | 2.5.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url](https://github.com/servo/rust-url) | The rust-url developers |
| `utf-8` | 0.7.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/SimonSapin/rust-utf8](https://github.com/SimonSapin/rust-utf8) | Simon Sapin |
| `utf8_iter` | 1.1.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/utf8_iter](https://github.com/hsivonen/utf8_iter) | Henri Sivonen |
| `utf8parse` | 0.2.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/alacritty/vte](https://github.com/alacritty/vte) | Joe Wilm, Christian Duerr |
| `utf_types` | 1.0.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/utf_types](https://github.com/hsivonen/utf_types) | Henri Sivonen |
| `uuid` | 1.29.3 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/uuid-rs/uuid](https://github.com/uuid-rs/uuid) | — |
| `want` | 0.3.2 | `MIT` | 間接依存 | [github.com/seanmonstar/want](https://github.com/seanmonstar/want) | Sean McArthur |
| `web-time` | 1.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/daxpedda/web-time](https://github.com/daxpedda/web-time) | — |
| `winapi` | 0.3.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/retep998/winapi-rs](https://github.com/retep998/winapi-rs) | Peter Atashian |
| `winapi-x86_64-pc-windows-gnu` | 0.4.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/retep998/winapi-rs](https://github.com/retep998/winapi-rs) | Peter Atashian |
| `windows` | 0.61.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-collections` | 0.2.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-core` | 0.54.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-core` | 0.61.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-core` | 0.62.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-future` | 0.2.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-implement` | 0.60.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-interface` | 0.59.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-link` | 0.1.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-link` | 0.101.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-link` | 0.2.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-numerics` | 0.2.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-registry` | 0.101.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-result` | 0.1.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-result` | 0.101.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-result` | 0.3.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-result` | 0.4.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-strings` | 0.101.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-strings` | 0.4.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-strings` | 0.5.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-sys` | 0.101.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-sys` | 0.59.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-sys` | 0.61.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | — |
| `windows-targets` | 0.52.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows-threading` | 0.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows_x86_64_gnu` | 0.52.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `windows_x86_64_msvc` | 0.52.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Microsoft |
| `writeable` | 0.6.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `yoke` | 0.8.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `yoke-derive` | 0.8.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zerocopy` | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | 間接依存 | [github.com/google/zerocopy](https://github.com/google/zerocopy) | — |
| `zerocopy-derive` | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | 間接依存 | [github.com/google/zerocopy](https://github.com/google/zerocopy) | — |
| `zerofrom` | 0.1.8 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerofrom-derive` | 0.1.8 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zeroize` | 1.9.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/RustCrypto/utils](https://github.com/RustCrypto/utils) | The RustCrypto Project Developers |
| `zerotrie` | 0.2.5 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerovec` | 0.11.9 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerovec-derive` | 0.11.7 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zmij` | 1.0.23 | `MIT` | 間接依存 | [github.com/dtolnay/zmij](https://github.com/dtolnay/zmij) | David Tolnay |

</details>

<details>
<summary>swiftify-ai のクレート（107件）</summary>

| クレート | 版 | ライセンス | 用途 | 出典 | 作者（Cargo.toml の authors） |
| --- | --- | --- | --- | --- | --- |
| `libc` | 0.2.191 | `MIT OR Apache-2.0` | **直接**：OS の C API | [github.com/rust-lang/libc](https://github.com/rust-lang/libc) | — |
| `lindera` | 7.4.0 | `MIT` | **直接**：日本語の読み（IPADIC を内蔵） | [github.com/lindera/lindera](https://github.com/lindera/lindera) | — |
| `llama-cpp-2` | 0.1.161 | `MIT OR Apache-2.0` | **直接**：翻訳モデルの推論（llama.cpp を内蔵） | [github.com/utilityai/llama-cpp-rs](https://github.com/utilityai/llama-cpp-rs) | — |
| `llama-cpp-sys-2` | 0.1.161 | `MIT OR Apache-2.0` | **直接**：llama.cpp/ggml のビルドとバインディング | [github.com/utilityai/llama-cpp-rs](https://github.com/utilityai/llama-cpp-rs) | — |
| `rten` | 0.28.0 | `MIT OR Apache-2.0` | **直接**：ONNX モデルの推論（CPU） | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-tensor` | 0.28.0 | `MIT OR Apache-2.0` | **直接**：テンソル | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | **直接**：シリアライズ | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | **直接**：JSON | [github.com/serde-rs/json](https://github.com/serde-rs/json) | — |
| `unicode-normalization` | 0.1.26 | `(MIT OR Apache-2.0) AND Unicode-3.0` | **直接**：Unicode の正規化 | [github.com/unicode-rs/unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | kwantam, Manish Goregaokar |
| `anyhow` | 1.0.105 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/anyhow](https://github.com/dtolnay/anyhow) | David Tolnay |
| `bytecheck` | 0.8.3 | `MIT` | 間接依存 | [github.com/rkyv/bytecheck](https://github.com/rkyv/bytecheck) | David Koloski |
| `bytecheck_derive` | 0.8.3 | `MIT` | 間接依存 | [github.com/rkyv/bytecheck](https://github.com/rkyv/bytecheck) | David Koloski |
| `byteorder` | 1.5.1 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/byteorder](https://github.com/BurntSushi/byteorder) | Andrew Gallant |
| `cfg-if` | 1.0.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/cfg-if](https://github.com/rust-lang/cfg-if) | Alex Crichton |
| `core_detect` | 1.0.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/thomcc/core_detect](https://github.com/thomcc/core_detect) | Thom Chiovoloni |
| `crawdad` | 0.4.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/daac-tools/crawdad](https://github.com/daac-tools/crawdad) | Shunsuke Kanda |
| `crossbeam-deque` | 0.8.8 | `MIT OR Apache-2.0` | 間接依存 | [github.com/crossbeam-rs/crossbeam](https://github.com/crossbeam-rs/crossbeam) | — |
| `crossbeam-epoch` | 0.9.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/crossbeam-rs/crossbeam](https://github.com/crossbeam-rs/crossbeam) | — |
| `crossbeam-utils` | 0.8.23 | `MIT OR Apache-2.0` | 間接依存 | [github.com/crossbeam-rs/crossbeam](https://github.com/crossbeam-rs/crossbeam) | — |
| `csv` | 1.4.0 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/rust-csv](https://github.com/BurntSushi/rust-csv) | Andrew Gallant |
| `csv-core` | 0.1.13 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/rust-csv](https://github.com/BurntSushi/rust-csv) | Andrew Gallant |
| `daachorse` | 5.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/daac-tools/daachorse](https://github.com/daac-tools/daachorse) | Koichi Akabe, Shunsuke Kanda |
| `displaydoc` | 0.2.7 | `MIT OR Apache-2.0` | 間接依存 | [github.com/yaahc/displaydoc](https://github.com/yaahc/displaydoc) | Jane Lusby |
| `either` | 1.19.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rayon-rs/either](https://github.com/rayon-rs/either) | — |
| `encoding_rs` | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | 間接依存 | [github.com/hsivonen/encoding_rs](https://github.com/hsivonen/encoding_rs) | Henri Sivonen |
| `encoding_rs_io` | 0.1.8 | `MIT OR Apache-2.0` | 間接依存 | [github.com/BurntSushi/encoding_rs_io](https://github.com/BurntSushi/encoding_rs_io) | Andrew Gallant |
| `enumflags2` | 0.7.12 | `MIT OR Apache-2.0` | 間接依存 | [github.com/meithecatte/enumflags2](https://github.com/meithecatte/enumflags2) | maik klein, Maja Kądziołka |
| `enumflags2_derive` | 0.7.12 | `MIT OR Apache-2.0` | 間接依存 | [github.com/meithecatte/enumflags2](https://github.com/meithecatte/enumflags2) | maik klein, Maja Kądziołka |
| `form_urlencoded` | 1.2.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url](https://github.com/servo/rust-url) | The rust-url developers |
| `glob` | 0.3.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/glob](https://github.com/rust-lang/glob) | The Rust Project Developers |
| `hashbrown` | 0.17.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/hashbrown](https://github.com/rust-lang/hashbrown) | — |
| `heck` | 0.5.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/withoutboats/heck](https://github.com/withoutboats/heck) | — |
| `icu_collections` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_locale_core` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_normalizer` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_normalizer_data` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_properties` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_properties_data` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `icu_provider` | 2.4.0 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `idna` | 1.1.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url/](https://github.com/servo/rust-url/) | The rust-url developers |
| `idna_adapter` | 1.2.2 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/idna_adapter](https://github.com/hsivonen/idna_adapter) | The rust-url developers |
| `itoa` | 1.0.19 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/itoa](https://github.com/dtolnay/itoa) | David Tolnay |
| `lindera-dictionary` | 7.4.0 | `MIT` | 間接依存 | [github.com/lindera/lindera](https://github.com/lindera/lindera) | — |
| `lindera-ipadic` | 7.4.0 | `MIT` | 間接依存 | [github.com/lindera/lindera](https://github.com/lindera/lindera) | — |
| `lindera-segmenter` | 7.4.0 | `MIT` | 間接依存 | [github.com/lindera/lindera](https://github.com/lindera/lindera) | — |
| `litemap` | 0.8.3 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rust-lang/log](https://github.com/rust-lang/log) | The Rust Project Developers |
| `memchr` | 2.8.4 | `Unlicense OR MIT` | 間接依存 | [github.com/BurntSushi/memchr](https://github.com/BurntSushi/memchr) | Andrew Gallant, bluss |
| `multiversion_no_op` | 1.0.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/multiversion_no_op](https://github.com/hsivonen/multiversion_no_op) | Henri Sivonen |
| `munge` | 0.4.7 | `MIT` | 間接依存 | [github.com/djkoloski/munge](https://github.com/djkoloski/munge) | David Koloski |
| `munge_macro` | 0.4.7 | `MIT` | 間接依存 | [github.com/djkoloski/munge](https://github.com/djkoloski/munge) | David Koloski |
| `num_cpus` | 1.17.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/seanmonstar/num_cpus](https://github.com/seanmonstar/num_cpus) | Sean McArthur |
| `once_cell` | 1.21.4 | `MIT OR Apache-2.0` | 間接依存 | [github.com/matklad/once_cell](https://github.com/matklad/once_cell) | Aleksey Kladov |
| `percent-encoding` | 2.3.2 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url/](https://github.com/servo/rust-url/) | The rust-url developers |
| `pin-project-lite` | 0.2.19 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/taiki-e/pin-project-lite](https://github.com/taiki-e/pin-project-lite) | — |
| `potential_utf` | 0.1.6 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `proc-macro2` | 1.0.107 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/proc-macro2](https://github.com/dtolnay/proc-macro2) | David Tolnay, Alex Crichton |
| `ptr_meta` | 0.3.2 | `MIT` | 間接依存 | [github.com/rkyv/ptr_meta](https://github.com/rkyv/ptr_meta) | David Koloski |
| `ptr_meta_derive` | 0.3.2 | `MIT` | 間接依存 | [github.com/rkyv/ptr_meta](https://github.com/rkyv/ptr_meta) | David Koloski |
| `quote` | 1.0.47 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/quote](https://github.com/dtolnay/quote) | David Tolnay |
| `rancor` | 0.1.3 | `MIT` | 間接依存 | [github.com/rkyv/rancor](https://github.com/rkyv/rancor) | David Koloski |
| `rayon` | 1.12.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rayon-rs/rayon](https://github.com/rayon-rs/rayon) | — |
| `rayon-core` | 1.13.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rayon-rs/rayon](https://github.com/rayon-rs/rayon) | — |
| `rend` | 0.5.4 | `MIT` | 間接依存 | [github.com/djkoloski/rend](https://github.com/djkoloski/rend) | David Koloski |
| `rkyv` | 0.8.18 | `MIT` | 間接依存 | [github.com/rkyv/rkyv](https://github.com/rkyv/rkyv) | David Koloski |
| `rkyv_derive` | 0.8.18 | `MIT` | 間接依存 | [github.com/rkyv/rkyv](https://github.com/rkyv/rkyv) | David Koloski |
| `rten-base` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-gemm` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-onnx` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-parallel` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-shape-inference` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-simd` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rten-vecmath` | 0.28.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/robertknight/rten](https://github.com/robertknight/rten) | Robert Knight |
| `rustc-hash` | 2.1.4 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/rust-lang/rustc-hash](https://github.com/rust-lang/rustc-hash) | The Rust Project Developers |
| `ryu` | 1.0.23 | `Apache-2.0 OR BSL-1.0` | 間接依存 | [github.com/dtolnay/ryu](https://github.com/dtolnay/ryu) | David Tolnay |
| `scopeguard` | 1.2.0 | `MIT OR Apache-2.0` | 間接依存 | [github.com/bluss/scopeguard](https://github.com/bluss/scopeguard) | bluss |
| `serde_core` | 1.0.230 | `MIT OR Apache-2.0` | 間接依存 | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `serde_derive` | 1.0.230 | `MIT OR Apache-2.0` | 間接依存 | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Erick Tryzelaar, David Tolnay |
| `simdutf8` | 0.1.5 | `MIT OR Apache-2.0` | 間接依存 | [github.com/rusticstuff/simdutf8](https://github.com/rusticstuff/simdutf8) | Hans Kratz |
| `smallvec` | 1.16.6 | `MIT OR Apache-2.0` | 間接依存 | [github.com/smallvec/smallvec](https://github.com/smallvec/smallvec) | The Servo Project Developers |
| `stable_deref_trait` | 1.2.1 | `MIT OR Apache-2.0` | 間接依存 | [github.com/storyyeller/stable_deref_trait](https://github.com/storyyeller/stable_deref_trait) | Robert Grosse |
| `strum` | 0.28.0 | `MIT` | 間接依存 | [github.com/Peternator7/strum](https://github.com/Peternator7/strum) | Peter Glotfelty |
| `strum_macros` | 0.28.0 | `MIT` | 間接依存 | [github.com/Peternator7/strum](https://github.com/Peternator7/strum) | Peter Glotfelty |
| `syn` | 2.0.119 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/syn](https://github.com/dtolnay/syn) | David Tolnay |
| `syn` | 3.0.10 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/syn](https://github.com/dtolnay/syn) | David Tolnay |
| `synstructure` | 0.14.0 | `MIT` | 間接依存 | [github.com/mystor/synstructure](https://github.com/mystor/synstructure) | Nika Layzell |
| `thiserror` | 2.0.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `thiserror-impl` | 2.0.21 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | David Tolnay |
| `tinystr` | 0.8.5 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `tinyvec` | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | 間接依存 | [github.com/Lokathor/tinyvec](https://github.com/Lokathor/tinyvec) | Lokathor |
| `tracing` | 0.1.44 | `MIT` | 間接依存 | [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Eliza Weisman, Tokio Contributors |
| `tracing-attributes` | 0.1.31 | `MIT` | 間接依存 | [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Tokio Contributors, Eliza Weisman, David Barsky |
| `tracing-core` | 0.1.36 | `MIT` | 間接依存 | [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Tokio Contributors |
| `typeid` | 1.0.3 | `MIT OR Apache-2.0` | 間接依存 | [github.com/dtolnay/typeid](https://github.com/dtolnay/typeid) | David Tolnay |
| `unicode-ident` | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | 間接依存 | [github.com/dtolnay/unicode-ident](https://github.com/dtolnay/unicode-ident) | David Tolnay |
| `url` | 2.5.9 | `MIT OR Apache-2.0` | 間接依存 | [github.com/servo/rust-url](https://github.com/servo/rust-url) | The rust-url developers |
| `utf8_iter` | 1.1.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/utf8_iter](https://github.com/hsivonen/utf8_iter) | Henri Sivonen |
| `utf_types` | 1.0.0 | `Apache-2.0 OR MIT` | 間接依存 | [github.com/hsivonen/utf_types](https://github.com/hsivonen/utf_types) | Henri Sivonen |
| `writeable` | 0.6.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `yoke` | 0.8.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `yoke-derive` | 0.8.4 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zerofrom` | 0.1.8 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerofrom-derive` | 0.1.8 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zerotrie` | 0.2.5 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerovec` | 0.11.9 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | The ICU4X Project Developers |
| `zerovec-derive` | 0.11.7 | `Unicode-3.0` | 間接依存 | [github.com/unicode-org/icu4x](https://github.com/unicode-org/icu4x) | Manish Goregaokar |
| `zmij` | 1.0.23 | `MIT` | 間接依存 | [github.com/dtolnay/zmij](https://github.com/dtolnay/zmij) | David Tolnay |

</details>

## 9. ビルドと開発だけに使うもの

配布物には入らない。

| 名前 | 用途 | ライセンス | 出典 |
| --- | --- | --- | --- |
| CMake、Ninja | ビルド | BSD-3-Clause、Apache-2.0 | [cmake.org](https://cmake.org)、[ninja-build.org](https://ninja-build.org) |
| Corrosion（`1499b14`、CMake の FetchContent で取得） | Rust を CMake から組み込む | MIT | [corrosion-rs/corrosion](https://github.com/corrosion-rs/corrosion) |
| Rust のツールチェーン（rustup、cargo） | Rust のビルド | MIT OR Apache-2.0 | [rust-lang.org](https://www.rust-lang.org) |
| cargo-about | `rust-crates.LICENSE`・`ai-crates.LICENSE` を作る | MIT OR Apache-2.0 | [EmbarkStudios/cargo-about](https://github.com/EmbarkStudios/cargo-about) |
| linuxdeploy、linuxdeploy-plugin-qt | Linux の tarball に Qt などを集める | MIT | [linuxdeploy](https://github.com/linuxdeploy/linuxdeploy) |
| glslc（shaderc）、SPIRV-Headers | AI の Vulkan シェーダーの変換 | Apache-2.0、MIT 系 | [google/shaderc](https://github.com/google/shaderc)、[KhronosGroup/SPIRV-Headers](https://github.com/KhronosGroup/SPIRV-Headers) |
| Inkscape | アイコンの書き出し | GPL-2.0-or-later | [inkscape.org](https://inkscape.org) |
| `tools/shape_atlas` | rounded-polygon-qmljs の図形から距離場の画像を作る（Swiftify 自身のコード） | GPL-3.0-or-later | このリポジトリ |
| `tools/audio-decoder-compare` | デコーダーの比較（Swiftify 自身のコード） | GPL-3.0-or-later | このリポジトリ |
| Qt Test | テスト | Qt の表記に従う | [qt.io](https://www.qt.io) |

### 研究用ツール

- `tools/pyshiro/model.rs`: [wavtechyukky/pyshiro](https://github.com/wavtechyukky/pyshiro/tree/49851cd4701d300eaf310b274f7c3b3e594d3824) の GPL-3.0-only 実装を Rust へ移植した研究用コード（2026-12-13）。本体の配布物には含めず、重みも同梱しない。詳細は [NOTICE](tools/pyshiro/NOTICE.md) を参照。
- `tools/phonsa/`: [YatingMusic/Phonsa](https://github.com/YatingMusic/Phonsa/tree/8c6abaa82a77a71738698bce745243121484654a)（© 2026 Hsuan-Yu, Yeh、MIT）の日本語歌唱境界処理を元にした評価用の再実装（2026-12-13）。[許諾文](tools/phonsa/LICENSE.reference)を参照。アプリと重みには同梱しない。
- `ai/tifa/`: Swiftify の独自実装。任意の補助プログラムだけが、システムの ONNX Runtime（MIT）、libarchive、FFmpeg の libswresample/libavutil にリンクする。上流コード・実行環境・重みは内蔵しない。モデルの利用条件は[歌唱境界候補](docs/singing-boundary-candidates.md)を参照。
- `tools/tifa-ggml/`: [tifa.cpp](https://github.com/KakaruHayate/tifa.cpp) と ggml を別に用意して評価する開発用ツール。通常の Swiftify にはリンクせず、上流コード・ライブラリ・重みを同梱しない。バージョンと実行条件は[評価手順](tools/tifa-ggml/README.md)を参照。

## 10. 外部サービスとデータ

コードは含まないが、アプリが通信する先。各サービスの利用規約は利用者とサービスの間のもので、このリポジトリのライセンスとは別。規約の内容は、下の表で書いたもの以外は確認していない。

### データの利用条件

| データ | 使う機能 | 条件と対応 |
| --- | --- | --- |
| Wikidata の項目（説明、日付、出身地、ジャンル、リンク、ファイル名） | アーティスト情報（D15） | CC0。表示義務はないが、出典として Wikidata へのリンクを置く |
| Wikipedia の要約（REST API `page/summary`） | アーティスト情報 | CC BY-SA 4.0。要約の下に「Wikipedia より、CC BY-SA 4.0」と記事へのリンクを表示する。改変せず、長さだけ制限する |
| Wikimedia Commons の署名・ロゴ・写真 | アーティスト情報 | ファイルごとのライセンス。Commons の `extmetadata` から作者とライセンス名を取り、画像の下に表示し、ファイルページへのリンクを付ける。Commons にない（フェアユースの）ロゴは表示しない |
| Wikimedia の API 全般 | アーティスト情報 | キー不要。User-Agent ポリシーに従い `Swiftify/<版> (https://github.com/swiftify-org/swiftify) Qt` を送る。1人のアーティストにつき最大6件、結果を30日間保存して再取得を抑える。設定がオフの間は一切送らない |
| AMLL TTML Database | 歌詞（単語ごとの時刻） | CC0（リポジトリの表示）。`raw.githubusercontent.com` から取得 |

### 通信するサービス

| サービス | 用途 | コードの場所 |
| --- | --- | --- |
| YouTube Music（InnerTube、googlevideo、字幕） | 検索、再生、ライブラリ、歌詞 | `spotify-core/src/youtube/` |
| Spotify（librespot、Web API、アカウント） | 再生とライブラリ（ENABLE_SPOTIFY 時） | `spotify-core`（librespot）、`src/spotify/` |
| Spotify Soloist（利用者が別に入れるプログラム） | Spotify の再生（SWIFTIFY_SOLOIST 時） | `src/soloist/` |
| 歌詞サービス: PetitLyrics、LyricsPlus（KPoe）、LRCLIB、NetEase、QQ Music、Kugou、PaxSenix（iTunes Search を含む）、BiniLyrics、lrc.red、BetterLyrics、Unison、FollowLyrics、AMLL TTML Database | 歌詞の取得 | `spotify-core/src/youtube/lrclib.rs` ほか |
| VocaDB、UtaiteDB | 曲の別名・読み | `spotify-core/src/youtube/lrclib/vocadb.rs` |
| Wikidata、Wikipedia、Wikimedia Commons | アーティスト情報 | `src/library/ArtistInfo.cpp` |
| MusicBrainz | Wikidata にある ID から外部リンクを表示するだけ | `src/library/ArtistInfo.h` |
| stats.fm | 統計画面 | `src/stats/StatsFmClient.cpp` |
| Hugging Face | AI モデルの取得（利用者が選んだ場合） | `src/ai/AiModels.cpp` |
| GitHub（raw） | ビルド時のフォント取得 | `CMakeLists.txt` |

## 11. アイデアだけを参考にしたもの（コードは含まない）

実装コードは複製せず、Material Audio（Swiftify）の構造に合わせて書いたもの。ライセンス上の義務はないが、出典として残す。「根拠」はそう判断した記録の場所。記録が見つからないものは載せていない。

| 機能 | コミット・日付 | 参考元 | 根拠 |
| --- | --- | --- | --- |
| 同期モデルの取得・処理方式の比較（移植なし） | 2026-12-13 | [MusicBeatSP `cad0f8c`](https://github.com/Kdroidwin/MusicBeatSP/tree/cad0f8ce503b194fe64426c7b28bc84e91f1e8d7/app/src/main/java/com/music/bitchord/data/lyrics)、`CtcModelStore.kt` と `CtcForcedLyricsAligner.kt` | 以前の `docs/third-party-code.md` |
| 歌詞の冒頭・末尾のクレジット行を除く処理 | 2026-12-11 | Lyricify Lyrics Helper、SPlayer | 以前の `docs/third-party-code.md` |
| A-B リピート、シークバーのホバー歌詞 | `3ce1e4e` | Audacious、fooyin、MusicBeatSP、SPlayer | 以前の `docs/third-party-code.md` |
| 歌詞タイミングダイアログ、全曲共通オフセット | `aef9488` | SPlayer、MusicBeatSP | 以前の `docs/third-party-code.md` |
| 曲ごとのデスクトップ通知 | `9821f26` | Strawberry、Quod Libet、DeaDBeeF、fooyin、Feishin | 以前の `docs/third-party-code.md` |
| 長い曲の再開位置（しきい値と保持数は Swiftify 独自） | `5f41f80` | MusicBeatSP `LongTrackResumeStore` | 以前の `docs/third-party-code.md` |
| ReplayGain のモードとプリアンプ | `2b63121` | Quod Libet、Auxio、fooyin、Strawberry | 以前の `docs/third-party-code.md` |
| キューの残り時間 | `83c2ab1` | RiMusic | 以前の `docs/third-party-code.md` |
| スリープタイマーの N 曲後 | `150da6e` | Namida（EULA のため、コードは参照していない） | 以前の `docs/third-party-code.md` |
| 同じアルバムの曲同士はクロスフェードしない | 2026-12-10 | Strawberry の `no_crossfade_same_album` | 以前の `docs/third-party-code.md` |
| 左右バランス・モノラル・左右入替 | 2026-12-10 | MusicBeatSP、Quod Libet | 以前の `docs/third-party-code.md` |
| AutoEq・Equalizer APO のパラメトリック EQ の読み込み（フィルター式は RBJ Audio EQ Cookbook） | 2026-12-10 | MusicBeatSP の AutoEQ と `EelEqParser`、AutoEq の ParametricEQ.txt 形式 | 以前の `docs/third-party-code.md` |
| アルバム・プレイリスト別の再生プロファイル（速度・EQ・クロスフェード・無音スキップ） | 2026-12-10 | MusicBeatSP の `PlaylistPlaybackProfile`（0e17fe79、83f5549） | 以前の `docs/third-party-code.md` |
| 無音スキップ（長い無音を両端だけ残して縮め、時計は省いた分だけ進める） | 2026-12-10 | MusicBeatSP が使う Media3 の `SilenceSkippingAudioProcessor`。閾値と保持時間の考え方のみで、コードは Swiftify 独自 | 以前の `docs/third-party-code.md` |
| アーティストページの署名・ロゴと外部メタデータ（Wikidata・Wikipedia・Commons） | 2026-12-10 | MusicBeatSP v3.4.3 の `ArtistSignatures.kt`・`AppleArtistLogo.kt`・`AppleArtistArt.kt`（表示の発想のみ。データ源とコードは独自） | 以前の `docs/third-party-code.md` |
| アーティストを分散するシャッフル（アーティストごとに等間隔へ配置） | 2026-12-10 | Martin Fiedler「The art of shuffling music」（2009）の balanced shuffle の考え方。コードは独自 | 以前の `docs/third-party-code.md` |
| 履歴の一時停止（ローカル統計・YouTube Music の履歴・検索を同時に止める） | 2026-12-10 | Metrolist の `pauseListenHistory`・`pauseSearchHistory`、RiMusic、OuterTune（発想のみ。期限付きの停止、停止中に始まった曲の扱いは独自） | 以前の `docs/third-party-code.md` |
| 一覧の絞り込み構文（`artist:` などのキー、除外、引用符、長さの比較）と、かな・幅・アクセントを区別しない照合 | 2026-12-10 | Quod Libet の検索構文、Strawberry・Tauon の絞り込み（発想のみ。構文は簡略化し、かなの扱いは独自） | 以前の `docs/third-party-code.md` |
| 波形シークバーとテンポ推定（スペクトル流束の自己相関、120 BPM を中心とする対数正規の重み） | 2026-12-10 | librosa の `onset_strength`・`tempo`（ISC、考え方のみ）、Namida・SoundCloud 型の波形シークバー（表示の発想のみ）。コードは独自 | 以前の `docs/third-party-code.md` |
| 歌詞の翻訳・表記の補正を曲の画面から行い、軽量・高精度のモデルを選ぶ | 2026-12-11 | MusicBeatSP v3.4.4 の歌詞翻訳と表記補正（発想のみ。モデル、プロンプト、補正の方式は独自） | 以前の `docs/third-party-code.md` |
| ビートに合わせたクロスフェード（Automix） | `b3f4f15` | MusicBeatSP の Automix（MusicBeatSP 側は Orchard（AGPL）の移植なので、コードは使っていない） | コミットメッセージ「MusicBeatSP's automix gave the idea; the code is new」、`docs/history/audits/2026-12-11-features.md` |
| 条件で曲を集めるプレイリスト（スマートプレイリスト） | `fa842ce` | Strawberry の `smartplaylists`（条件・並び順・上限） | `docs/history/audits/2026-12-11-features.md`「参考にしたもの」 |
| 歌詞の手動編集 | `fa842ce` | MusicBeatSP の `lyricseditor`、fooyin の歌詞エディター | 同上 |
| 歌詞を画面の上から3分の1の位置に保つスクロール、手で動かした後の4.5秒の停止 | `c7aec16` | MusicBeatSP | コミットメッセージ「MusicBeatSP-inspired upper-third scrolling, 4.5s manual pause」 |
| YouTube Music の音量の正規化（サービスが測った loudnessDb を使う） | `84ed3b1` | YouTube 自身のプレーヤーの動作 | コミットメッセージ「as YouTube's own player does」 |
| バックボーカルとデュエットの表示 | `86ca816` | Apple Music の TTML の形式（`x-bg`、`ttm:agent`。LyricsPlus が配信するもの） | コミットメッセージ |
| YouTube Music の音声の範囲取得（ブロックの保持と先読み） | 2026-12 | Sonora の ytmusic-rs（GPL-3.0-or-later）の範囲入力の設計 | `docs/youtube-music-integration.md`「Sonora の範囲入力の設計を参考に」 |
| プレーヤースクリプト解読の準備と再利用 | 2026-12 | ytm-rs の `src/jsc.rs` の EJS の設計 | `spotify-core/src/youtube/resolver_assets/NOTICE.md` |
| ばねで動くモーション | `d53a691`、`4868f4f` | Material 3 Expressive（M3E）のモーションの仕様（Google） | コミットメッセージ |
| UI の文字に Google Sans Flex を選んだこと | — | end-4/dots-hyprland（「end4's face」） | `CMakeLists.txt` のコメント |
| デスクトップの配色の読み込み | `77e33b5` ほか | end-4 の生成する配色、DankMaterialShell の `dms-colors.json`、matugen（他のアプリが書くファイルを読む相互運用で、コードは使っていない） | コミットメッセージ |

### 比較・評価しただけのもの

採用はしていないか、設計の比較に使っただけのもの。コードは含まない。

- iPad への音声送信の方式: Snapcast、GStreamer、WebRTC、Sendspin、SonoBus と比べた（`4c7b2a0`、[`docs/audio-output-devices.md`](docs/audio-output-devices.md)）。
- ボーカル分離の比較: Mel-Band RoFormer、Demucs、UVR、python-audio-separator、JamendoLyrics の評価データ（`24a49e2`）。
- 歌唱のタイミングモデルの評価: HubertFA、mbfa-japanese（`fded2e4`）、DiffSinger（`7f91e99`）、JamendoLyrics（`9bbc2ac`）。
- 同期モデルの取得方式: MusicBeatSP `cad0f8c`（`dfa3957`、移植なし）。
- YouTube Music のバックエンド候補: YouTube.js、NewPipeExtractor、Metrolist、ytm-rs、youtui、InnerTubeX、Refryt など（[`docs/youtube-music-backend.md`](docs/youtube-music-backend.md)）。Refryt は「独立したリゾルバーとタイムアウト設計は参考になる」と書かれているが、実際に取り入れたかは記録から確認できなかった（参考にした可能性はあるが推測）。
- 機能の比較調査: [`docs/history/source-reviews/`](docs/history/source-reviews/) の各プレーヤー（MusicBeatSP、Strawberry、fooyin など）。

カラオケ表示（`6f254b3`）など、参考元が記録に書かれていない機能は載せていない。

## 12. 参照プロジェクトのライセンス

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

モデルやデータはコードと別に扱う。AI 機能のモデルはどれも同梱せず、利用者が選んだものを配布元から取得する。タイミング補正の MMS 300M は CC BY-NC 4.0 なので、設定画面に「商用利用はできません」と表示する。一覧は [AI 機能](docs/ai-features.md#モデル)。


GPL-3.0-only の部分を含むため、本体と結合した配布物は全体として GPL-3.0 の条件で配布する（[1 節](#1-本体のライセンス)）。
## 13. このファイルの更新方法

依存を足す・外す・版を上げるときは、同じコミットでこのファイルも直す。

1. Rust のクレートを変えたら、ライセンス文を作り直す。

   ```sh
   cargo install --locked cargo-about --features cli
   (cd spotify-core && cargo about generate --locked --no-default-features --features capi,spotify about.hbs -o ../packaging/licenses/rust-crates.LICENSE)
   (cd ai && cargo about generate --locked --features vulkan about.hbs -o ../packaging/licenses/ai-crates.LICENSE)
   ```

   [8 節](#8-rust-クレート)の件数と表も合わせて直す。`about.toml` が許すライセンスに入らないクレートは、cargo about がエラーにする。
2. C++・Qt・システムのライブラリを足したら、[5 節](#5-リンクするライブラリとランタイム)に結合の仕方と一緒に書き、配布物に入るならライセンス文を `packaging/licenses/` に置いて `CMakeLists.txt` のインストール対象と各パッケージのスクリプトの確認に加える。
3. 他のプロジェクトのコードを移植したら、該当ファイルの先頭に出典、著作権表示、ライセンス、改変の旨と日付を書き、[4 節](#4-移植翻案したコード)に行を足す。
4. コードを使わずアイデアだけを参考にしたら、コミットメッセージに参考元を書き、[11 節](#11-アイデアだけを参考にしたものコードは含まない)に行を足す。
5. 新しいプロジェクトを参考にするときは、先に [12 節](#12-参照プロジェクトのライセンス)でライセンスを確かめる。
