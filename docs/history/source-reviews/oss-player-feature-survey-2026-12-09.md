# OSS 音楽プレイヤーの機能調査と移植（2026-12-09）

> 当時の調査記録。 [現行の製品要件](../../../AGENTS.md) · [機能監査](../../feature-audit.md) · [ロードマップ](../../development-roadmap.md)

Linux、Windows、macOS、Android の OSS 音楽プレイヤーから、独自性が高く実用的な機能を探した。見つけた機能は `integration` に独自実装で取り込んだ。商用サービス（YouTube Music、Spotify、Apple Music）の公式クライアントは比較対象から外した。ソースは `references/` の浅いクローンを使い、README だけでなく設定項目、UI、実装コードとリリース履歴を読んだ。コードは複製していない。各機能は Swiftify の既存構造に合わせて独自に書き、出典はコミットメッセージとこの記録に残した。

## 調査条件

| 対象 | 参照リビジョン | 主な対象 OS |
| --- | --- | --- |
| MusicBeatSP | `913376c`（v3.4.4、2026-12-08） | Android、デスクトップ |
| Quod Libet | `141c692` | Linux |
| DeaDBeeF | `740f10d` | Linux、Windows、macOS |
| Strawberry | `ccc3180` | Linux、Windows、macOS |
| fooyin | `4a7887b` | Linux |
| Audacious | `17f55ed` | Linux、Windows |
| cmus | `521444c` | Linux（端末） |
| Tauon | `0398aa5` | Linux |
| Feishin | `1ebd61b` | デスクトップ（Electron） |
| Harmonoid | `ae3099f` | デスクトップ、Android |
| Namida | `15ec366` | Android |
| SimpMusic | `1a516e2` | Android |
| OuterTune | `1b91406` | Android |
| Metrolist | `85c3967` | Android |
| RiMusic | `9d1fdbf` | Android |
| Auxio | `a4ce8f4` | Android |
| Gramophone | `ab0099f` | Android |
| SPlayer | `40d9ec6` | デスクトップ |
| LDDC | `84631e8` | デスクトップ（歌詞ツール） |
| AMLL（applemusic-like-lyrics） | `9db9236` | 歌詞描画ライブラリ |

ビルドとオンライン機能の実行は行っていない。2026-12-09 夕方に Quod Libet、DeaDBeeF、Harmonoid、RiMusic、Auxio、Gramophone、Audacious、cmus、SPlayer のクローンを追加した。

## アプリ別の独自機能と判断

価値と難易度は、Swiftify の製品要件（YouTube Music 中心、Linux 優先、Spotify 無効構成）に照らした評価。難易度の小は1コミット、中は数日以内で既存構造に収まるもの、大は音声経路や新しい外部データ源を伴うもの。

| アプリ | 確認した独自機能 | Swiftify の状況 | 価値 | 難易度 |
| --- | --- | --- | --- | --- |
| MusicBeatSP | A-B リピート、長い曲の再開位置（`LongTrackResumeStore`：15分以上、URI の SHA-256、終端5秒以内で消去）、デスクトップ版の全体歌詞オフセット、モノラル・バランス・チャンネル入替、重み付きシャッフル（Efraimidis–Spirakis）、v3.4.3 のアーティスト署名（ロゴ）表示とプレイリスト単位の操作 | A-B、再開位置、全体オフセットを移植。DSP、重み付きシャッフル、署名、プレイリスト単位の設定は未着手 | 高 | 小〜大 |
| Audacious | A-B リピート | 移植済み | 高 | 小 |
| fooyin | A-B リピート、通知プラグイン、ReplayGain のモードとプリアンプ | 3件とも移植済み | 高 | 小〜中 |
| SPlayer | シークバーにホバーした位置の歌詞を表示、`audioDelayCompensation`（全体の遅延補正） | 2件とも移植済み | 高 | 小 |
| Strawberry | OSD・デスクトップ通知、ReplayGain、検索構文、同じアルバム内ではクロスフェードしない（`no_crossfade_same_album`） | 通知・ReplayGain は移植済み。検索構文とアルバム内クロスフェードは未着手 | 中〜高 | 中 |
| Quod Libet | 通知プラグイン、ReplayGain（トラック・アルバム）、検索構文、モノラル・バランス系の出力処理、再生回数で偏りを抑えるシャッフル | 通知・ReplayGain は移植済み。検索構文、DSP、偏りを抑えるシャッフルは未着手 | 中〜高 | 中 |
| DeaDBeeF | 通知プラグイン、キュー末・アルバム末で停止 | 通知は移植済み。停止条件は未着手 | 中 | 小 |
| Feishin | 通知、コマンドパレット、ラジオ・プレーヤーのフィルター（`playerFilters`） | 通知は移植済み。パレットとフィルターは未着手（Ctrl+K は使用済み） | 中 | 中 |
| Namida | スリープタイマーの「N 曲後」、「次に再生」の順序保持（play after） | N 曲後を移植済み。順序保持は未着手（現在の「次に再生」は直後に挿入するため、続けて使うと逆順になる） | 中〜高 | 小 |
| Gramophone | スリープタイマーの時間切れ後に曲の終わりまで再生 | 未着手。フェード全体と組み合わせると音量が戻る設計上の問題があり、設計が必要 | 中 | 小〜中 |
| Auxio | ReplayGain の「アルバム再生中はアルバム値」、リピート時に一時停止 | ReplayGain の自動を移植済み。リピート時の一時停止は未着手 | 中 | 小 |
| RiMusic | キューの合計時間（`showTotalTimeQueue`）、再生履歴の一時停止（`pauseListenHistory`）、月別プレイリスト | 合計時間を移植済み（終了時刻も表示）。履歴の一時停止と月別リストは未着手 | 中 | 小〜中 |
| OuterTune・Metrolist | 再生履歴の一時停止 | 未着手 | 中 | 小 |
| Tauon | ダイアクリティカルマークを区別しない検索（`diacritic_search`） | 未着手。日本語向けのかな・全角半角の同一視と合わせて検討 | 中 | 中 |
| SimpMusic | SponsorBlock の `music_offtopic` 区間を飛ばす | 未着手。外部サービスに曲 ID を送るため、任意設定とプライバシー評価が前提 | 低〜中 | 中 |
| Harmonoid、cmus、LDDC、AMLL | 今回の記録には独自機能の比較結果がない | LDDC と AMLL は歌詞の参考として以前の調査で扱った。次回は個別に再調査する | — | — |

## 今回実装した機能

| コミット | 機能 | 参考元 | 検証 |
| --- | --- | --- | --- |
| `3ce1e4e` | A-B リピート（Ctrl+Alt+L、再生メニュー、シークバーに区間を表示）とシークバーのホバー歌詞プレビュー | Audacious、fooyin、MusicBeatSP、SPlayer | `tst_playback` の模擬試験 |
| `aef9488` | 歌詞タイミングダイアログ（曲別、100 ms 単位）と全曲共通オフセット（±2000 ms） | SPlayer、MusicBeatSP（デスクトップ） | `tst_playback` |
| `9821f26` | 曲ごとのデスクトップ通知（初期値オフ。ウィンドウが非アクティブなときだけ、カバー付き、前の通知を置き換え） | Strawberry、Quod Libet、DeaDBeeF、fooyin、Feishin | 試験用バスの通知サーバーで呼び出しと `(iiibiiay)` を確認 |
| `5f41f80` | 15分以上の曲を前回の位置から再開（URI のハッシュで最大100曲保持） | MusicBeatSP | `tst_playback` |
| `2b63121` | ReplayGain の自動・アルバム・トラック、タグ付きファイルのプリアンプ、タグなしファイルの補正（各 ±15 dB、ピークで制限） | Quod Libet、Auxio、fooyin、Strawberry | Rust 単体試験と `tst_playback` |
| `83c2ab1` | キューの残り時間と終了時刻 | RiMusic | `tst_views`（cage） |
| `150da6e` | スリープタイマーを N 曲後に停止（1〜20曲） | Namida | `tst_playback`、ロシア語の幅を `tst_views` で確認 |

いずれも Spotify 無効の Release 構成でビルドし、関連する Qt 試験、翻訳カタログ、アイコン名、QML 文の試験を通した。qmllint の警告数は変更前と同じ55件。実デスクトップでの操作、通知の見た目、実ファイルの ReplayGain の聴感は未確認。

## 調査で見つけた問題

- **クロスフェードが YouTube Music とローカル曲で効かない** `PlaybackController::pollPlayback` がローカル曲と YouTube Music の曲を除外し、Rust の `crossfade_track_as` は Spotify 無効構成でエラーを返す。設定画面には項目が表示されるが、主用途では何も起きない。直すには `spotify-core/src/output.rs` の `LocalOutput` に2つ目の音源スロットを用意し、`LocalShared::fill` で2つの `RenderQueue` を混ぜる必要がある（中〜大）。対応するまで設定を隠すかどうかも判断が必要。**2026-12-10 に解決**：`LocalOutput` にフェードアウト中の曲のスロットを追加し、デバイスのコールバックで混合する方式で実装した（[機能監査 P15](../../feature-audit.md)）。
- **曲別の歌詞オフセットの UI が失われていた** 2026-11-30 の歌詞パネル整理で操作が消えていた。`aef9488` で復元した。

## 未実装の候補（次回）

| 順位 | 機能 | 参考元 | 価値・難易度 | 前提と注意 |
| --- | --- | --- | --- | --- |
| 1 | アーティスト署名（アーティスト名のロゴ）の表示 | MusicBeatSP v3.4.3（`ArtistSignatures.kt`、`AppleArtistLogo.kt`、`AppleArtistArt.kt`、コミット `b66c4a5`・`b67571f`・`1a17038`） | 高・中〜大 | MusicBeatSP は第三者の artist-signature API（https の任意 URL、LRU キャッシュ）と Apple Music カタログの編集ロゴを使う。データ源の利用条件と権利、API キーの要否（AGENTS.md はキー必須の方式を採らない）、アーティスト名を外部へ送るプライバシー、任意設定と既定値、キャッシュ上限、取得できないときの表示を先に調べる |
| 2 | プレイリスト単位の設定と操作 | MusicBeatSP v3.4.3（`83f5549`、`1a17038`） | 中〜高・中 | 何をプレイリストごとに保存するか、リリース履歴とコードで確認する |
| 3 | 再生履歴の一時停止 | RiMusic、OuterTune、Metrolist | 中・小 | ローカル統計と YouTube Music の履歴送信の両方を止めるか分けるか |
| 4 | 検索構文と、かな・全角半角・ダイアクリティカルマークを区別しない絞り込み | Quod Libet、Strawberry、Tauon | 中・中 | 1万曲で1文字約4 ms の既存の絞り込みに対する性能 |
| 5 | モノラル化・左右バランス・チャンネル入替・クロスフィード | Quod Libet、MusicBeatSP | 中・中 | Rust DSP 経路に追加。音声時計とテンポ変更への影響を測る |
| 6 | 時間切れ後に曲の終わりまで再生 | Gramophone | 中・小〜中 | フェード全体と組み合わせたときの音量の扱い |
| 7 | 「次に再生」の順序保持、キュー末・アルバム末で停止、リピート時に一時停止 | Namida、DeaDBeeF、Auxio | 中・小 | キューの意味が変わるものは上流 PR #169 と合わせて判断 |
| 8 | YouTube Music とローカル曲のクロスフェード、アルバム内では行わない設定 | Strawberry | 高・中〜大 | 上記の音声経路の変更。ギャップレス（P09）と同じ箇所 |
| 9 | 月別プレイリスト、コマンドパレット、ラジオのフィルター、偏りを抑えるシャッフル | RiMusic、Feishin、Quod Libet、MusicBeatSP | 中・中 | パレットには Ctrl+K 以外のキーが必要 |
| 10 | 波形シークバー、デスクトップ歌詞、ふりがな・ローマ字 | 複数 | 中・大 | 調査と設計の記録を先に残す。ローマ字は上流 PR #172 を確認する |
| 11 | SponsorBlock の音楽外区間の省略 | SimpMusic | 低〜中・中 | 外部送信を伴うため任意設定。送る情報を最小にする |

## 2026-12-10 の実装状況

上の表の1、2、5、8は2026-12-10に実装した。

| 候補 | 実装 | 判断 |
| --- | --- | --- |
| 1 アーティスト署名・ロゴ | Wikidata の署名（P109）とロゴ（P154）を Wikimedia Commons から表示し、Wikipedia の要約、結成・生年、出身、ジャンル、公式サイト、MusicBrainz へのリンクを加えた（`src/library/ArtistInfo.*`） | MusicBeatSP の3ファイルを確認した。`ArtistSignatures.kt` は利用者が設定する第三者 API（既定のサーバーなし）、`AppleArtistLogo.kt` は第三者サービス経由で取得した Apple の Web トークンで `amp-api.music.apple.com` を呼ぶ（他人の開発者トークンの流用で、編集ロゴの権利も不明）、`AppleArtistArt.kt` は iTunes Search API と `music.apple.com` の HTML 内 JSON を使う。いずれも採らず、キー不要で利用条件の明確な Wikimedia を使った。既定でオフ、初回に送る情報を説明して同意を求める。YouTube チャンネル ID（P2397）で照合し、ない場合は MusicBrainz か Discogs の ID を持つ項目の中で名前が一致する一つ（同名が複数なら Wikipedia の記事数で3倍以上離れた一つ）だけを採る。結果は30日（見つからなければ7日）保存。画像は Commons の作者とライセンスを表示し、要約には CC BY-SA 4.0 の出典を付ける |
| 2 プレイリスト単位の設定 | アルバム・プレイリスト別の速度、EQ カーブ、クロスフェード、無音スキップ | `PlaylistPlaybackProfile`（`0e17fe79`、`83f5549`）の項目のうち、Swiftify の音声経路で意味のあるものを採った。アートワーク表示の切替は対象外 |
| 5 チャンネル操作・クロスフィード | バランス、モノラル、左右入替、libbs2b のクロスフィード（MIT、移植） | 上記のとおり |
| 8 クロスフェード | ローカル曲と YouTube Music | 上記のとおり |
| 無音スキップ | 2秒を超える無音を両端0.5秒ずつに縮め、時計は省いた分だけ進める | MusicBeatSP が使う Media3 `SilenceSkippingAudioProcessor` の考え方。歌詞と再生位置を録音の時刻に保つため、時計の扱いは独自 |
| 9（一部）偏りを抑えるシャッフル | よく聴く曲を先にする方式（MusicBeatSP `QueueShuffle.kt` の移植、GPL-3.0-only）とアーティスト分散 | 月別プレイリスト、コマンドパレット、ラジオのフィルターは未着手 |
| 3 再生履歴の一時停止 | ローカル統計、YouTube Music の履歴、検索履歴をまとめて止める。1時間か再開まで | Metrolist は統計と YouTube 側を一つの設定で止める。Swiftify も同じく一つにまとめ、YouTube 側だけを止める恒久設定を別に置いた |
| 4 検索構文と、かな・全角半角・ダイアクリティカルマークを区別しない絞り込み | 一覧の検索欄と一覧の絞り込みに適用。1万曲で1文字約0.7 ms | Quod Libet の構文のうち、キー、除外、引用符、長さの比較を採った。正規表現、論理和、数値の範囲は採っていない |
| 10（一部）波形シークバー | 没入型プレーヤーに波形とテンポ（BPM）。ローカル曲は全体を先に解析、YouTube Music は聴いた区間から | デスクトップ歌詞、ふりがな・ローマ字は未着手 |

実通信の確認（2026-12-10、CachyOS、`SWIFTIFY_LIVE_WIKIMEDIA=1 tst_artistinfo`）：YOASOBI をチャンネル ID から Q95688943 に特定するまで約3.3秒、Michael Jackson を名前から Q2831 に特定し署名（Commons、パブリックドメイン）を得るまで約3.5秒、2回目はディスクから0 ms。Commons のサムネイルは現在 `thumb.wikimedia.org` から配信され、URL に `utm_` の追跡パラメーターが付くため、取り除いてから使う。

## MusicBeatSP の次回の調査方針

- 最新のリリース履歴（タグとコミット）と実装コードを照合する。リリースノートの記述だけで判断しない。
- 一般的な再生機能だけでなく、表示（アーティスト署名、カバー・背景、キャンバス）、カスタマイズ（テーマ、レイアウト、操作の配置）、歌詞（取得元、照合、表示、編集、翻訳）、プレイリスト単位の設定、ライブラリ、キュー、統計を幅広く調べる。
- 各機能について、Swiftify の現状、移植の価値と難易度、外部サービスへの依存、ライセンスと配布条件を記録する。外部データ源を使う機能は利用条件とプライバシーを先に確認する。

## ライセンスと出典

今回はコードを複製せず、機能の考え方だけを参考に独自実装した。出典は各コミットのメッセージとこの記録に残した。

**2026-12-10 訂正** 当初の表は GPL-3.0-only と GPL-3.0-or-later を区別せず、AGPL-3.0 は結合できないかのように書いていた。ヘッダーとパッケージの宣言を確認し直し、正しい表を [第三者のコードとクレジット](../../third-party-code.md#参照プロジェクトのライセンス) に移した。主な訂正は次のとおり。

| 当初の記述 | 訂正 |
| --- | --- |
| MusicBeatSP、Feishin、SimpMusic、OuterTune、Metrolist、RiMusic、LDDC は GPL-3.0 で「表示を残せば部分移植できる」 | 「or later」の表示がないため GPL-3.0-only。取り込めるが、移植部分は GPL-3.0-only と表示する。Strawberry、fooyin、Tauon、Auxio、Gramophone は GPL-3.0-or-later |
| AGPL-3.0（SPlayer、AMLL）は「コードを取り込むと配布条件が変わるため、設計の参考にとどめる」 | GPL-3.0 第13条で結合できる。取り込んだ部分は AGPL-3.0 のまま残り、その条件も満たす必要がある。AMLL は AGPL-3.0-only |
| 「BSD-2-Clause・zlib：Audacious、DeaDBeeF（本体）」 | Audacious は BSD-2-Clause、DeaDBeeF 本体と Plugin SDK は zlib。DeaDBeeF のプラグインは GPL-2.0・LGPL-2.1 が混在し、GPL-2.0-only のファイルは取り込めない |
| PolyForm Strict は「改変と再配布を認めない」 | 記述は正しい。Harmonoid のコードは使わない |
