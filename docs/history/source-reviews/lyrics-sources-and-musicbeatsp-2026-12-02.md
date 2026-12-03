# 外部歌詞ソースと MusicBeatSP の再調査

2026-12-02 JST。Swiftify の基準版は `73883d3`。MusicBeatSP の `main` は Kdroidwin の `9a2983ad8226dae6c9ed1ece3900f8b55a187d0d`、最新タグは `v3.4.3` (`0b1a901`)。 [確認した実装][musicbeat] · [タグ][version] · [先行する `abcac366` の実装レビュー](musicbeatsp-source-review.md)

## 取得元の判断

新規プロバイダーの追加は 0 件。公開エンドポイント、第三者アプリでの利用条件、照合に必要な録音メタデータ、既存ソースを補う取得実績を確認した。通信はクラウドから公開ページまたは文書化された読み取り API に限定し、認証情報の送信やアクセス制限の回避は行っていない。以下の所要時間はその都度の応答時間で、取得率、p95、提供元の稼働率の推定には使えない。

| 取得元 | 確認した内容と判断 |
| --- | --- |
| LiriQo | Al Farrizi の [`9511c244`][liriqo] は第三者向け GET を文書化し、標準の公開要求はキー不要と説明する。`/health` は 200、v1.5.5、`auth: required` を返した。匿名の `/lyrics` には 200 の例がある一方、動画 ID による `/search` は 403。対象 ED の速さ優先／全件待機は 5.03／6.72 秒で、どちらも既存の YouTube Music 経路と重複する行同期 1 件だった。楽曲名と歌唱者の検索は 1.29 秒で Unison 1 件。ボカロの「ロキ／みきとP」は 2.56 秒で別歌唱者のカバーだけを返した。クライアント実装の MIT ライセンスで上流歌詞の表示・保存条件は確認できず、配信元ごとの許諾と録音照合の情報を確認する必要がある。 [公開 API と利用案内][liriqo] · [MIT ライセンス][liriqolicense] |
| Kuwo Music | LiriQo は LRCX の文字・単語タイミングを公開レスポンスへ正規化すると記載。ユーザー向けの公式規約と Web サイト（クラウドでは 500）を確認。第三者が歌詞を取得・表示・キャッシュできる公式 API を確認できなかった。 [公式利用規約][kuwo] · [LiriQo の対応形式][liriqoformats] |
| Migu Music | 公式カタログの入口は 200。LiriQo は MRC を扱う。MusicBeatSP は同サービスの検索に加えて Migu のアプリ向け検索、歌詞 URL と専用 `Origin`／`Referer` にフォールバックする。公式利用規約からそのアプリ向け経路の第三者利用と歌詞再表示の許諾を確認できなかった。 [Migu 利用規約][migu] · [MusicBeatSP のアダプター][liricode] |
| QQ Music の QRC | Swiftify の既存行同期 LRC と、QRC の詳細時刻は別経路。MusicBeatSP は曲を検索して PaxSenix の QQ 変換 API へ送信し、個々のタイムスタンプと CJK 行を整形する。LiriQo の `qq_portato` も候補だが、今回の ED で QQ の結果はなかった。QQ の開発者サイトは 200。公開仕様で第三者プレーヤーに詳細歌詞を提供する条件を確認できなかった。 [QQ の開発者サイト][qqopen] · [Tencent の利用条件][tencent] · [MusicBeatSP のアダプター][qqcode] |
| タイピングチューブ | 対象 ED に対応するユーザー投稿ページが公開されている。現行規約は自動化によるサービス利用、無断転載や大量取得を禁止し、権利者案内では当サイト内の再生分について説明する。自動取得は試していない。MusicBeatSP が公開ページの解析で扱うマイタイピングは別サービスで、同サイトの規約でも掲載内容の転用、複製を禁止する。 [対象ページ][typingexample] · [利用規約][typingterms] · [権利者案内][typingrights] · [マイタイピングの規約][mytyping] · [MusicBeatSP のアダプター][typingcode] |
| SimpMusic Lyrics | 上流の公開 OpenAPI は 200。既知のサンプルと対象 ED の動画 ID はいずれも 403。応答本文では SimpMusic クライアント専用と明記していた。 [SimpMusic の設定資料][simpdocs] · [OpenAPI][simpapi] |
| VocaDB／UtaiteDB | 公開 API を確認。`ロキ` の検索で みきとP／鏡音リンの原曲と別歌唱者のカバーが別項目で返った。ボカロの原曲照合、投稿 ID や多言語表記の候補。公開ライセンスは帰属表示付きのメタデータ再利用を許諾し、歌詞を適用対象から除外する。今回の ED の検索は 0 件。 [公開 API][vocadbapi] · [ライセンス][vocadbterms] |
| CDCat | 日本の同人・アニメ・VOCALOID 向けに公開 JSON API と検索のレート制限を文書化。公開トラック検索は対象曲・「ロキ」ともに 200、0 件。カタログは CC BY-SA 4.0。歌詞の利用は参照・識別に限定されている。 [API 文書][cdcat] · [利用規約][cdcatterms] |
| Musixmatch、Kugeci、Megalobiz | Musixmatch にはキーを発行する公式開発者 API がある。キーを使用した通信や契約上の利用は未確認。今回クラウドから開発者サイトと Megalobiz への接続はプロキシで 403、Kugeci の公開入口は HTTP 403。 [Musixmatch 公式 SDK][musixmatch] · [公式 API コレクション][musixmatchapi] |
| 国内の歌詞・カラオケサイト | 対象曲は歌ネット・うたてん、対象 TV サイズは JOYSOUND でも確認できる。J-Lyric の公式案内は閲覧許諾と複製・転載の禁止を明記。各サイトの公開閲覧をサードパーティーへの自動取得や表示の許諾としては扱わなかった。 [歌ネット][utanet] · [うたてん][utaten] · [JOYSOUND][joysound] · [J-Lyric の案内][jlyric] |

既存の BetterLyrics は公式サイトへ到達できた。Portato QQ と PaxSenix の Spotify／Musixmatch のキーが必要だった過去の調査を覆す公開の条件は確認できなかった。Genius の公開 API は開発者向けのメタデータ検索を提供する。歌詞本文の HTML 取得経路は追加しなかった。 [前回の判断](../../youtube-music-integration.md#外部歌詞ソース-13-種と実測結果) · [BetterLyrics][betterlyrics] · [Genius API][genius]

## Luov の ED とフル収録版

- 公式 ED の YouTube ID は `1__lAvsdai8`、公式 MV は `ze8zMuysnJA`。同じ題名のニコニコ版 `sm46922888` は公開ページのメタデータで 90 秒。YouTube の公式ページからの直接の長さの取得は、このクラウドから 403 だった。ソニーミュージックの告知が楽曲名と歌唱者を確認する根拠になる。 [公式 ED][ed] · [公式 MV][mv] · [ニコニコ版][nico] · [ソニーミュージック][sony]
- LRCLIB の `track_name=ロールプレイングライフ&artist_name=Luov` は 200（260 ms）。曲名・歌唱者が一致した 216 秒と 221 秒の行同期と非同期の候補があった。90 秒の候補は返らず、この応答の時刻はフル収録版に限られる。 [LRCLIB 公開 API][lrclib]
- Unison の `song` と `artist` による検索は 200（443 ms）。TTML は別動画 `5kFsa90aWn8`、ISRC `JPU902603981` に紐付いている。公開 API の `v` 指定で ED は 404（484 ms）、別動画は 200（437 ms）。任意有効の既存 Unison を使う場合も、動画の一致を確認せずこの TTML を ED に適用する根拠はない。 [Unison API][unison]
- LiriQo で ED の動画 ID を指定した場合の行同期は `ytm_line`、上流表示は Musixmatch。Swiftify の通常の YouTube Music 歌詞取得で同じ結果を利用できるかは、この仲介 API の成功からは判定できない。 [LiriQo の取得元一覧][liriqoformats]

## 既存プロバイダーの拡張余地

LRCLIB v1 は、行 LRC と並行して `hasWordSync` と Lyricsfile YAML を返す。軽量な v2 の検索を 7 曲で試すと、詳細同期フラグを返したのは英語曲「Shape of You」のみで、日本語の 5 クエリでは 0 件だった。詳細同期候補 1 件の v1 本文は 47,501 B（うち YAML は 37,742 B）。この小標本では日本語曲の改善を確認できなかった。詳細同期を採用する場合は、YAML の安全な解析と上限、秒数と録音の再確認、既存 LRC へのフォールバックが必要になる。v2 検索はベータで、本文取得に追加リクエストが必要。 [API 文書][lrclib] · [Lyricsfile 仕様][lyricsfile] · [サーバー実装と構成][lrclibsrc]

Unison の公開条件は、全ソースを公開した OSI 承認ライセンスのアプリで全ユーザーに無料提供する利用を認める。API の運用案内は 2027-02-07 までに曲ページ付きの Unison 名とプロフィール付きの投稿者名を表示するよう求める。基準版のアダプターから画面に渡るのは提供元名で、投稿者リンクは連携していない。個別の歌詞本文の権利はデータライセンスの範囲外。 [利用・帰属表示の案内][unison] · [データライセンス][unisonlicense]

## MusicBeatSP の実装比較

| 対象 | コードで確認した挙動と Swiftify での扱い |
| --- | --- |
| プロバイダーと照合 | `8f09ebc` 以降は LiriQo の Apple／Kuwo／Migu などを使う。`6021c43` まで検索表記と Apple 地域カタログの再照合を追加。アダプターは動画 ID、分離した曲名・アーティスト、自由入力の検索を使い分ける。手動エディターのスコアは NFKC とタイトル／アーティスト／アルバム／尺の重み付けで候補を表示する。タイトルの分離は Swiftify の既存照合と相性がよい。ライブ注記を外した再検索やタイトル単独候補を自動同期に使う場合は録音の別確認が必要。 [LiriQo アダプター][liricode] · [スコア実装][scorer] |
| 並列、取消、キャッシュ | スロット 3、上位プロバイダー待ち最大 3 秒、失敗クールダウン、先に確定した候補で残りを取消、同時検索の重複排除を実装。500 件上限、成功 24 時間／ミス 5 分。キャッシュと実行中のキーに動画 ID が入らず、キャッシュの尺は 10 秒単位。共有コルーチンに乗るので呼び出し元の取消と内部リクエストの終了は独立。Swiftify の録音キー、キャンセル、短い待機窓を維持し、考え方だけを参照した。 [取得エンジン][fetchengine] · [キャッシュ][fetchcache] · [障害クールダウン][healthcache] |
| エディターと詳細同期 | 別候補の試聴、行や単語の時刻シフト、保存と埋め込みを実装。再生中かつ前景の描画クロックで日付付きの再生サンプルを補間し、ワイプを描画段階で進める。`ebf47e5` は行境界で前の歌詞が一瞬戻る問題を修正。Swiftify には独立の Alignment Lab、補正時計と Scene Graph の歌詞描画があり、Android のエディターや依存は移植していない。選択候補の試聴とワンクリック比較は将来候補。 [編集画面][editor] · [時刻編集][editorclock] · [歌詞描画][renderer] · [行境界の修正][flashfix] |
| 音符 | `withInstrumentalGaps` は既知の歌唱終了と次の行に 4 秒以上の間隔があると空行を挿入し、先頭の長い前奏も扱う。推定終了だけから間奏を判定しない考え方は Swiftify の既存実装に取り込み済み。 [間奏の判定][gap] · [描画][renderer] |
| 画像・メモリ | デスクトップの `DesktopArtworkCache` はデコード済み画像を 4 B/画素で計上し 32〜128 MiB の範囲に制限。Android の次曲画像は 1 件のみを指定サイズで待機後取得する。一方、オフラインデスクトップのファイル画像は `readBytes()` 後にフルデコードし、`DesktopMediaCache` の URL → パス map には容量制限がない。Qt 側では表示サイズに合わせた画像取得とバイト上限の考え方を採用し、JVM のヒープ比や固定の正方形切り抜きは適用しなかった。 [デコード済み画像キャッシュ][artwork] · [次曲の先読み][artprefetch] · [メディアキャッシュ][mediacache] |
| プレイリスト | 初回を表示し、詳細表示の裏で継続を読み、実曲とおすすめを分離。`fillIn` は既存 ID 集合をページごとに組み直し、リストを連結する。取得後にスタックの存在を確認し、スタックに残るページは完了まで読み進める。Swiftify でページ差分を扱う際はプレイリスト内の重複出現 ID とページ外要求の寿命も扱う必要がある。 [カタログ][catalogue] · [詳細の継続処理][paging] |
| キューと音声 | デスクトップキューは出現 ID を優先し、順序の復元は ID → 複数の位置の map を使い、1000 曲でも反復線形探索を行わない。Android は最近の再生 25 件にキュー履歴を制限。デスクトップは次曲準備と変換の再利用バッファを持ち、Android は PCM 形式と出力経路に応じた処理を持つ。Swiftify の既存 Rust 音声出力を用いる。キュー全体のコピーと連続再生の計測を伴う将来の改善候補。 [デスクトップキュー][queue] · [Android の履歴][queuehistory] · [デスクトップ音声][audio] · [PCM 変換][sink] |

MusicBeatSP の GPL-3.0 ソースは Kdroidwin と各実装の貢献者に帰属する。今回はコードによる設計比較で、MusicBeatSP のビルドや性能計測は行っていない。Kotlin／JNI、歌詞、取得結果、学習モデル、バイナリを持ち込んでいない。 [MusicBeatSP の GPL-3.0][musicbeatlicense] · [先行調査の出典と帰属](musicbeatsp-source-review.md#provenance-and-distribution)

[musicbeat]: https://github.com/Kdroidwin/MusicBeatSP/tree/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d
[version]: https://github.com/Kdroidwin/MusicBeatSP/releases/tag/v3.4.3
[liriqo]: https://github.com/AlFarrizi-Studio/LiriQo/blob/9511c2449b382379df24b9e8c0bb69968a48a445/README.md#-api-reference
[liriqoformats]: https://github.com/AlFarrizi-Studio/LiriQo/blob/9511c2449b382379df24b9e8c0bb69968a48a445/README.md#-providers
[liriqolicense]: https://github.com/AlFarrizi-Studio/LiriQo/blob/9511c2449b382379df24b9e8c0bb69968a48a445/LICENSE
[kuwo]: https://www.kuwo.cn/static/page/customer/customerservice.html
[migu]: https://passport.migu.cn/portal/protocol?hisver=20261012&sourceid=204019
[qqopen]: https://open.y.qq.com/
[tencent]: https://www.tencentmusic.com/en-us/protocol.html
[typingexample]: https://typing-tube.net/movie/show/77075
[typingterms]: https://typing-tube.net/terms
[typingrights]: https://typing-tube.net/rightful_person
[mytyping]: https://typing.twi1.me/support/terms-of-use/
[simpdocs]: https://www.simpmusic.org/docs/guide/settings
[simpapi]: https://api-lyrics.simpmusic.org/v3/api-docs
[vocadbapi]: https://wiki.vocadb.net/docs/public-api
[vocadbterms]: https://wiki.vocadb.net/docs/license
[cdcat]: https://cdcat.net/docs/api
[cdcatterms]: https://cdcat.net/terms
[musixmatch]: https://github.com/musixmatch/musixmatch-sdk
[musixmatchapi]: https://www.postman.com/musixmatch-dev/musixmatch-apis/collection/pqm8o6w/lyrics-api
[utanet]: https://www.uta-net.com/song/401215/
[utaten]: https://utaten.com/lyric/sz26102309/
[joysound]: https://www.joysound.com/web/search/song/1216443
[jlyric]: https://j-lyric.net/info/e373.html
[betterlyrics]: https://betterlyrics.org/
[genius]: https://docs.genius.com/
[ed]: https://www.youtube.com/watch?v=1__lAvsdai8
[mv]: https://www.youtube.com/watch?v=ze8zMuysnJA
[nico]: https://www.nicovideo.jp/watch/sm46922888
[sony]: https://www.sonymusic.co.jp/artist/Luov/info/587618
[lrclib]: https://lrclib.net/docs
[lyricsfile]: https://github.com/tranxuanthang/lyricsfile
[lrclibsrc]: https://github.com/tranxuanthang/lrclib/blob/ffdfed4dd8288f9065f5562508c13705cbe0436c/ARCHITECTURE.md
[unison]: https://github.com/better-lyrics/unison/blob/466a7c6598c39ee1aecf952b021ee252d0018bd3/README.md
[unisonlicense]: https://github.com/better-lyrics/unison/blob/466a7c6598c39ee1aecf952b021ee252d0018bd3/LICENSE-DATA.md
[liricode]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/LiriQoLyrics.kt
[qqcode]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/QQMusicLyrics.kt
[typingcode]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/providers/MyTypingLyricsClient.kt
[scorer]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/feature/lyricseditor/domain/model/LyricsMatchScorer.kt
[fetchengine]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/LyricsFetchEngine.kt
[fetchcache]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/LyricsFetchCache.kt
[healthcache]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/LyricsProviderHealth.kt
[editor]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/feature/lyricseditor/ui/LyricsEditorScreen.kt
[editorclock]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/feature/lyricseditor/ui/LyricsTimestampEditor.kt
[renderer]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/ui/player/NowPlayingScreen.kt
[flashfix]: https://github.com/Kdroidwin/MusicBeatSP/commit/ebf47e5
[gap]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/lyrics/LyricGaps.kt
[artwork]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/linux-offline/desktopApp/src/main/kotlin/com/music/bitchord/desktop/DesktopArtwork.kt
[artprefetch]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/playback/PlaybackArtworkPrefetcher.kt
[mediacache]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/linux-offline/desktopApp/src/main/kotlin/com/music/bitchord/desktop/DesktopMediaCache.kt
[catalogue]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/data/YtMusicRepository.kt
[paging]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/ui/MainViewModel.kt#L3262-L3310
[queue]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/linux-offline/desktopApp/src/main/kotlin/com/music/bitchord/desktop/DesktopQueue.kt
[queuehistory]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/app/src/main/java/com/music/bitchord/playback/QueueHistory.kt
[audio]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/linux-offline/desktopApp/src/main/kotlin/com/music/bitchord/desktop/DesktopAudioEngine.kt
[sink]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/linux-offline/desktopApp/src/main/kotlin/com/music/bitchord/desktop/DesktopAudioSink.kt
[musicbeatlicense]: https://github.com/Kdroidwin/MusicBeatSP/blob/9a2983ad8226dae6c9ed1ece3900f8b55a187d0d/LICENSE
