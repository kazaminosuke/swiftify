# Swiftify の YouTube Music 統合

CachyOS の Qt 6.12.1、QCoro 0.13.0、Rustup 1.100.0、Wayland、PipeWire で統合した。通常起動では既存のホーム、検索、アルバム、アーティスト、プレイリストとキューを YouTube Music で使用する。「ローカルファイル」は同じ画面から開く。通信なしでローカル画面から始める場合は `swiftify --local-only`、Spotify 対応ビルドの従来モードは `swiftify --enable-spotify`。

## 接続と実装

Linux でアカウントを接続するには Firefox、ユーザー専用のメモリ上の実行時ディレクトリ、デスクトップの Secret Service が必要。設定の「アカウント」から接続し、開いた専用 Firefox プロファイルで YouTube Music にログインする。画面の手順で付属の一時アドオンを読み込み、接続コードを貼り付けて、引き渡しを承認する。Swiftify はループバック接続の Origin、Host、使い切りトークンと入力サイズを確認し、YouTube Music で認証済みと確認できたセッションを製品用のキーリング項目に保存する。通常の Firefox プロファイルや検証専用のキーリング項目にはアクセスしない。

- カタログは固定した `ytmapi-rs` の型とパーサー、Caya の棚とページ送り、ytmusicapi の開始・終了時刻の処理を利用する。カタログ、プレーヤー、音声の通信は一つの reqwest クライアントを共有する。認証ヘッダーは Music の API と初期取得、および明示的に許可した再生履歴パスに限る。CachyOS の検証環境で HTTP/2 のストリームがステータス受信前に切断されたため、製品のクライアントは HTTPS の HTTP/1.1 を使用する。
- 再生は WEB_REMIX が提示する音声形式を Rust で解決する。Caya と ytm-rs 由来の EJS は `rquickjs 0.15.0` に統一した。実行時間、ヒープ、スタック、待ち行列を制限し、アイドル時は QuickJS ランタイムを解放し、待機するワーカースレッドを再利用する。ディスクに保存するのは公開プレーヤーに対応する検証済みの抽出ソースだけ。認証情報や署名済み URL、QuickJS バイトコードは保存しない。
- Sonora の範囲入力の設計を参考に、音声を既存の Rust デコーダーと DSP に直接渡す。各入力は最大 8 個の 64 KiB ブロックを保持する。AAC では提示された索引範囲を先行取得する。再シークは同じ音源の索引とブロックを共有する。通信とバッファは再生やシークの世代に合わせて破棄できる。CDN が明示的に拒否した入力は打ち切る。
- 次曲のプレーヤー処理、先頭ブロックと必要な索引を先読みする。現状の曲送りは既存キューの終端通知から次曲の再生を要求する。デバイスコールバックでのサンプル連続切り替えは今後の作業。
- 行の開始・終了時刻は既存の再生時計に接続した。Enhanced LRC と TTML の単語同期は既存のローカル再生経路で利用できる。YouTube Music からの単語時刻は未確認。

上流の著作権表示はインストール時のライセンス一覧にも含まれる。 [抽出器の出典](../spotify-core/src/youtube/resolver_assets/NOTICE.md) [カタログの出典](../spotify-core/src/youtube/catalogue-NOTICES.txt)

## ライブラリ・保存・登録

サインイン中はサイドバーに「アルバム」「アーティスト」「履歴」が出る。アルバム・アーティストの一覧と「マイプレイリスト」は共通の絞り込みと並べ替え（最近追加、タイトル、アーティスト／作成者）を使う。アルバムのページから保存・解除、他者のプレイリストのページからライブラリへの保存・解除、アーティストのページから登録・解除ができる。アルバムとアーティストの書き込みは応答を確認した後に同じ対象を再取得し、サービスが変更後の状態を示さない場合は「まだ反映されていない」と表示して元の状態を残す。プレイリストの保存・解除とプレイリスト削除は、ライブラリ一覧の再取得で結果を判定する。削除の応答が確認できなかった場合も要求は再送せず、一覧から消えていれば削除済みとして扱う。

アーティストのページは「すべての曲」（サービスの曲一覧プレイリスト）と「すべてのリリースを表示」（アルバムとシングルの完全な一覧）を開ける。大きなプレイリストは先頭ページを表示した後、続きのページを背景で追加し、表示位置を動かさない。並べ替えはすべてのページと出現 ID が揃ってから有効になる。「履歴」はアカウントの再生履歴を表示し、曲の「その他」メニューから履歴の項目を削除できる。認証済みの再生では一定時間後、許可した `s.youtube.com/api/stats/playback` へ履歴を記録する。

検索欄で Enter を押した検索語と、結果から再生した検索語を「最近の検索」としてこのコンピューターだけに最大20件保存する。個別削除、全削除、「設定」→「再生」→「検索履歴」での無効化ができ、無効化とアカウントの明示的な切り替えで削除する。アカウント名・ハンドル・画像は `account/account_menu` から取得して設定の YouTube Music 欄に表示する。メールアドレスは取得結果から除外する。

## 音質・出力デバイス・通信障害

「設定」→「再生」→「音質」の「YouTube Music」で、最高音質（Opus 774、AAC 141、Opus 251 の順）、AAC（AAC 141、Opus 774、AAC 140 の順）、データ節約（Opus 249／250、AAC 140 の順）を選ぶ。サービスが提示した形式の中から選び、変更は次の曲から適用する。実際に配信された形式は C ABI `swiftify_core_youtube_play` の完了値（itag、コーデック、コンテナ、平均ビットレート、サンプルレート、チャンネル数）から、設定画面とサウンドパネルに「Opus · 135 kbps · 48 kHz · itag 251」のように表示する。

「出力デバイス」は PulseAudio 互換層（PipeWire）のシンクを一覧し、Swiftify 自身のストリーム（プロセス ID が一致するシンク入力）だけを選んだシンクへ移す。選んだデバイスが外れた間はサーバーが移した先で再生を続け、再接続されると選んだデバイスへ戻す。「システムの既定」に戻すと既定のシンクへ移す。既存の出力喪失時の一時停止と、再生操作での出力再構築は維持した。

YouTube Music の曲で配信の読み込みが途切れた場合と、再生開始時にサービスへ到達できなかった場合は、止まった位置から 2・4・8・16 秒後に読み込み直す。利用者が一時停止すると再試行を止め、15 秒以上再生が続けば回数をリセットする。拒否や利用不可は再試行せずに表示する。

## 外部歌詞

再生を始めると、まず YouTube Music の標準歌詞を読み込む。標準歌詞がない・同期していない場合と、「単語単位の同期歌詞を探す」（既定でオン）が有効で標準歌詞が行同期の場合は、「設定」→「歌詞」でオンにした取得元に問い合わせる。行同期の標準歌詞は先に表示し、よりよい歌詞が見つかったときに差し替える。

標準歌詞があるときは、その本文を照合の基準にする。外部の歌詞は、本文の 3-gram の一致度と、同じ行の開始時刻の一致（1.5 秒以内の行が 7 割以上）で確かめ、別の曲や別バージョンの歌詞を除く。標準歌詞に足せるものがない取得元（行同期しか返さないものなど）には問い合わせない。

既定の取得元は、実測した同期精度の順に LyricsPlus、AMLL TTML Database、PetitLyrics、Kugou、NetEase、LRCLIB、QQ Music、VocaDB。ほかの 7 つは個別に有効化できる。並び順は同等品質の候補間で用いる。

- **AMLL TTML Database**: CC0 の単語同期歌詞。公開リポジトリの索引（約 460 KB）を 24 時間に一度だけ読み、曲名とアーティストを手元で照合する。翻訳・読みの `span` は本文から除く。
- **VocaDB・UtaiteDB**: 動画 ID でボカロ曲と歌ってみたの原曲を特定し、本文（同期なし）を取得する。歌詞を改変したカバーは除く。

外部取得は並列数、期限、取得元ごとの `Retry-After` を管理する。曲名、アーティスト、曲長、メタデータの確認方法と同期粒度を評価し、精度が優る候補に短い待ち時間を取る。曲、サインイン状態、無効化設定が変化したら不要な要求を取り消す。直後のキュー候補だけ先読みする。

見つかった歌詞はメモリと `~/.cache/Swiftify/lyrics` に保存し、同じ曲で問い合わせを繰り返さない。保存の単位は曲と取得設定。単語同期は 60 日、行同期は 7 日、同期なしは 2 日、「なし」は 12 時間で取り直す。応答しなかった取得元があるときは保存しない。アカウントを切り替えると消去する。

曲名・作詞作曲などの表記が歌詞の冒頭や末尾に混ざる取得元（Kugou、QQ Music、LyricsPlus、LRCLIB など）があるため、外部の歌詞からは歌い出しの前と歌い終わりの後のクレジット行を除く。

「歌詞ツール」の「ほかの歌詞を探す」では、オンにした取得元の歌詞を並べて選べる。カバーなどは曲名・アーティスト名を変えて検索できる。選んだ歌詞はその曲の歌詞として保存し、「この曲に保存した歌詞の使用をやめる」で元に戻せる。ローカル曲でも使える。ローカル曲の歌詞を自動で探す設定は既定でオフ。

### 2026-12-11 の実測

匿名の実通信、48 曲（J-POP・ボカロ・英語・K-POP・カバー・オルゴール版など）。旧は変更前の既定 6 取得元と照合方法。

| 標準歌詞 | 曲数 | 旧 | 新 |
| --- | ---: | --- | --- |
| 行同期 | 33 | 行同期 33（外部には問い合わせない） | **単語同期 31**、行同期 2（外部は別バージョンのみで、除外） |
| 同期なし | 1 | 単語同期 1 | 単語同期 1 |
| なし（オリジナル曲・カバー） | 9 | 単語同期 3・行同期 1・同期なし 2 | 単語同期 3・行同期 1・**同期なし 5** |
| なし（オルゴール・ピアノ版など） | 5 | 同期なし 1 | 同期なし 1 |

単語同期が見つかった曲の応答は約 30 ms（LyricsPlus が応答した曲の中央値）で、問い合わせは 1 回。外部で見つからない曲は 0.8〜4.3 秒だが、標準歌詞がある場合は先に表示しているので待たない。

カバーの表示名と歌唱者、投稿者、原曲候補を分け、時刻は録音を照合できた場合に使う。原曲だけを確認できた場合は本文を原曲版の非同期歌詞として表示する。YouTube 字幕は対象動画だけを確認し、手動字幕のイベント時刻とセグメントのオフセットを保持する。自動字幕は非同期の補助とする。

外部取得元には曲名・アーティスト・アルバム・曲長のうち照合に必要な値を送る。動画別の取得元は動画 ID を送る。外部歌詞サービスにアカウントの Cookie、認証情報、再生 URL を送らない。設定で外部取得を無効にできる。取得元と同期の有無は歌詞パネルに表示する。歌詞取得元の一覧と過去の実測は下記の 2026-12-01 の記録を参照。 [実装・品質監査](history/audits/2026-12-02.md)

YouTube Music の曲とローカル曲には利用者の LRC・TTML ファイルを関連付けられる。歌詞ツールの「この曲に歌詞ファイルを使う」で選んだファイルを `~/.local/share/Swiftify/lyrics/` にコピーし（YouTube Music の曲は `<動画ID>.lrc` か `.ttml`）、どの取得元よりも優先する。AI で補正した歌詞は `.swiftify.ttml` に保存する。「この曲に保存した歌詞の使用をやめる」でこれらのファイルを削除し、取得元へ問い合わせ直す。

メイン画面の歌詞パネルは左端のつまみをドラッグして広さを変えられる。つまみにフォーカスして `←` で広げ、`→` で狭められる。設定値は256〜640論理 px の範囲で保存し、狭いウィンドウでは設定値を維持したまま表示幅を調整する。キューの幅は従来の固定値を使う。

実装の入口は [`PlaybackController::runLoadLyrics`](../src/playback/PlaybackController.cpp)、[歌詞の解析](../src/playback/Lyrics.cpp)、[外部歌詞の取得](../spotify-core/src/youtube/lrclib.rs)。幅調整の入口は [メイン画面の `lyricsWidthDivider`](../qml/Main.qml) と [設定の保存](../src/app/Settings.cpp)。

## インストール

`tools/build-cachyos-release.sh --install` が Spotify 無効の Release を最大4ジョブで `../experiments/swiftify-release` にビルドし、`../dist/swiftify-<版>-cachyos-x86_64/` に配布ディレクトリを作ってから現在のユーザーへインストールする。アプリは `~/.local/opt/swiftify`、コマンドは `~/.local/bin/swiftify`、ランチャー項目は `~/.local/share/applications/swiftify.desktop`。同じコマンドで更新し、配布ディレクトリの `install.sh`／`uninstall.sh` でビルドせずに再インストール・削除できる。設定（`~/.config/Swiftify`）、データ、キャッシュ、キーリングの接続は変更しない。試験は従来どおり `XDG_CONFIG_HOME` などを別ディレクトリに向けた試験用プロファイルで行い、製品用プロファイル（既定の XDG ディレクトリ）と分ける。 [インストールの説明](../packaging/cachyos/README.md)

## ビルドと引き継ぎ

Linux の Qt ビルドには `libsecret-1` のヘッダーと pkg-config が必要。CachyOS では標準の `libsecret` パッケージを使用する。Rustup のツールチェーンで以下を実行できる。

```sh
cmake -S . -B ../experiments/swiftify-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DENABLE_SPOTIFY=OFF
CARGO_BUILD_JOBS=1 cmake --build ../experiments/swiftify-build --parallel 4
cargo test --manifest-path spotify-core/Cargo.toml --locked --no-default-features --features capi --jobs 4 -- --test-threads=1
cargo test --manifest-path native-audio/Cargo.toml --locked --jobs 4 -- --test-threads=1
```

コマンドは順番に実行する。CachyOS で GPU と実デスクトップを使わず `tst_views` を検証する起動方法と、見送った項目は [フリーズ後の検証](#フリーズ後の検証) を参照。

カタログのフィクスチャ、URL と応答範囲のチェック、拒否と通信キャンセル、既存のローカル再生・歌詞の回帰試験はアカウントなしで実行できる。実機の通信試験はワークスペースの `experiments/catalogue/integration-probe` と `experiments/swiftify-youtube-core`、測定結果は `benchmarks/catalogue` と `benchmarks/swiftify-youtube-core` に置いた。アカウントを使う試験は明示的に承認を得た検証専用セッションを標準入力経由で読み込む。曲は CC BY の `NPdgPZ0u3zQ` と `Pk9vPMurHVo`。 [楽曲の出典](https://www.incompetech.com/music/royalty-free/)

## CachyOS での確認結果

| 入力 | 試行 | 再生要求から完了 | 最初の時計更新 | 一時停止中の 8,375 ms シーク |
| --- | ---: | ---: | ---: | ---: |
| Premium Opus 774 | 1 | 619 ms | 630 ms | 41 ms |
| Premium AAC 141 | 1 | 754 ms | 764 ms | 284 ms |

音声は試験専用の PipeWire 出力モニターで確認した。上表の試行は最初の時計更新直後に一時停止したため、モニターの信号検出時刻は再生開始の測定値に使用していない。AAC でテンポを 1.25 倍にし、バッファが入れ替わった後の約 200 ms で再生位置が 250 ms 進むことも確認した。Opus から同じコアでローカル音声に切り替え、シークできた。

別の試行で Premium Opus 774 を2曲シーク・再開し、両方とも曲末に到達した。試験全体は245.82秒。1曲目の時計で残り8秒の時点から2曲目を先読みし、2曲目の再生要求は1.81 msで完了した。1曲目の終端通知から次の時計更新までは22.06 ms。試験中の Rust 音声プロセスの PSS は中央値55,379 KiB、最大55,469 KiB、CPU 使用率は1論理コアの3.84％。終端を起点にした時計の測定なので、デバイス出力のサンプル間隔は未計測。

CachyOS の Qt リリースビルドで CTest 18件、Rust コアで67件、ネイティブ音声ライブラリで8件が通過した。Qt の検証では、実際の匿名応答を既存のホームと検索結果に表示し、アカウント設定を開いた。

匿名カタログでは複合検索で 20 曲・1 アルバム・2 アーティスト・3 プレイリストを取得した。ホーム、プレイリスト、ラジオの2ページ目と、開始・終了付き歌詞31行を確認した。Firefox で付属アドオンを読み込んだ際のループバック通信と、独立した Secret Service への保存・復元・削除は試験専用データで確認した。この統合時点では、ラジオから開始したキューは最初の2ページで構成された。現在の挙動は機能監査、後日の実アカウントでの製品操作は専用の実機記録を参照。 [機能監査](feature-audit.md) [認証済み製品 UI の実機検証](youtube-music-product-ui-validation.md)

固定プレーヤー3件について、人工の署名と `n` に対する出力ハッシュが参照実装と一致した。統合版の Caya 初期化は146〜245 ms、EJS はキャッシュなしで4,514 ms、キャッシュ再読み込みで204 msだった。ウォーム時の変換は約1 ms。初回計測は条件ごとに1試行。

## フリーズ後の検証

以下の Qt テストはリポジトリのルートから順番に実行する。`tst_views` は Qt の OpenGL 読み戻しを使うため、実デスクトップから隔離した Cage と Mesa の CPU レンダラー `llvmpipe` で実行する。他のテストはオフスクリーンと専用 D-Bus で実行する。Cage と `llvmpipe` がない環境では、`tst_views` の結果を未検証として記録する。 [フリーズの時系列と確認できた事実](history/cachyos-freeze-2026-11-29.md)

```sh
env -u WAYLAND_DISPLAY -u DISPLAY -u AT_SPI_BUS_ADDRESS \
  QT_QPA_PLATFORM=offscreen QT_QPA_PLATFORMTHEME=generic \
  QT_QUICK_BACKEND=software LIBGL_ALWAYS_SOFTWARE=1 \
  dbus-run-session -- ctest --test-dir ../experiments/swiftify-build \
    --output-on-failure --parallel 1 -E '^tst_views$'
```

```sh
(
  test_runtime=$(mktemp -d) || exit
  trap 'rmdir -- "$test_runtime" 2>/dev/null || true' EXIT
  env -u WAYLAND_DISPLAY -u DISPLAY -u AT_SPI_BUS_ADDRESS -u QT_QUICK_BACKEND \
    DBUS_SESSION_BUS_ADDRESS="unix:path=$test_runtime/no-session-bus" \
    XDG_RUNTIME_DIR="$test_runtime" XDG_CURRENT_DESKTOP=wlroots \
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    QT_QPA_PLATFORM=wayland QT_QPA_PLATFORMTHEME=generic \
    QSG_RHI_BACKEND=opengl LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe LP_NUM_THREADS=2 \
    cage -- ctest --test-dir ../experiments/swiftify-build \
      --output-on-failure --parallel 1 -R '^tst_views$'
)
```

2026-11-29 の再開作業では、CachyOS、Qt 6.12.1、Rust 1.100.0 の Spotify 無効 Release ビルドを最大4ジョブで通した。試験は重ねずに実行した。

2026-12-03 の全体監査では、同じ手順で Release ビルドの CTest 19件と `tst_views`（Cage、88 秒）を順に通した。Rust は native-audio 12件と spotify-core 116件（Spotify 機能付きは137件）。 [全体監査](history/audits/2026-12-03.md)

| 範囲 | 結果 |
| --- | --- |
| CTest | 18件通過。内訳はオフスクリーン17件と、隔離したソフトウェア描画の `tst_views`。`tst_views` の内部では176件通過、macOS のメニューバー1件をスキップ。幅調整と旧来の狭幅レイアウトの回帰を含む。 |
| Rust コア | 77件通過。ALSA 出力を要するテストと、明示実行の性能測定の計2件を既定どおり除外。LRCLIB の曲・版の照合と無効入力を含む。 |
| ネイティブ音声 | 8件通過。出力デバイス依存の3件を既定どおり除外。 |

未検証は、認証済みの製品 UI での LRCLIB 取得と出典表示、実デスクトップでの幅調整・拡大率ごとの操作性、代替歌詞の同期精度。以前の匿名 C ABI で確認した単曲の実通信は参考記録とする。実デスクトップの GUI 操作、GPU を使う実機試験とフリーズ再現はこの作業では実施していない。

### 2026-11-29 午後の実装後の検証

同じ環境で、ライブラリ・保存・登録、音質と出力デバイス、通信障害の再試行、外部歌詞の連鎖とローカル歌詞を実装した後、ビルドとテストを最大4ジョブ・逐次で実行した。

| 範囲 | 結果 |
| --- | --- |
| CTest | 18件通過（オフスクリーン17件、隔離した Cage と `llvmpipe` の `tst_views`）。`tst_local` にライブラリの保存・登録・全リリース・長いプレイリストのページ追加・最近の検索・アカウント名、曖昧なプレイリスト削除の確認読込、`tst_playback` に音質と配信形式の表示、通信障害の再試行と一時停止での中止、取得元の順序を追加 |
| Rust コア | 84件通過（明示実行の2件を除外）。外部歌詞の照合・Kugou の応答解析・アカウント情報からのメール除外・コレクション操作の分類を追加 |
| ネイティブ音声 | 8件通過（出力デバイス依存の3件を除外） |
| 実通信（匿名） | 製品 C ABI で匿名検索45曲の外部歌詞を取得（上記の表）。アカウントへの書き込みは実行していない |

未検証: 認証済みの製品 UI での保存・登録・履歴削除・アカウント名の表示（実アカウントへの書き込みは承認後に実施）、Premium での音質選択と表示、物理デバイスでの出力切替と再接続、実回線断からの自動再開、実デスクトップでの新しい画面の表示と操作。

### 2026-11-30 実機不具合修正・UX改善後の検証

CachyOS、Qt 6.12.1、Rust 1.100.0 の Spotify 無効 Release 構成で、全修正反映後に `--parallel 4`（Cargo は `CARGO_BUILD_JOBS=4`）でビルドし、試験は重ねず逐次実行した。

#### 日本語・ボカロ・カバー歌詞ソース再評価（30曲実測）とロケール影響

| 取得元 | 同期取得率（30曲） | 単語同期 | レイテンシ（p50 / p95） | 採否・備考 |
| --- | --- | --- | --- | --- |
| LRCLIB | 26 / 30 | 0 | 325 ms / 656 ms | 主ソース維持（高安定・バイリンガル検索強化） |
| PetitLyrics | 25 / 30 | **25 / 30 (`<wsy>`)** | 168 ms / 354 ms | **副ソースとして新規採用**（`ロキ` 等を補完、日本語強い） |
| Kugou | 18 / 30 | 0 | 270 ms / 1029 ms | 副ソースフォールバック維持（カバー・中華圏補完） |
| LyricsPlus (`prjktla`) | 0 / 30（ミラー変動） | 0 | — | ミラー不安定のため見送り |
| BetterLyrics / SimpMusic | HTTP 401/Turnstile / 403 | — | — | 実環境からの直接利用不可のため見送り |
| NetEase | 0 / 30 | 0 | 358 ms | 未認証検索制限・訳詞混入のため見送り |

YouTube Music ロケール比較では、`hl=en, gl=US` だと `千本桜 - Senbonzakura (feat. Hatsune Miku)` 等の英日併記・ローマ字化により照合が外れやすかったが、アプリ言語に合わせた `hl=ja, gl=JP`（および日本語セクション名に対応した生 JSON フォールバック）で本来の日本語メタデータ・検索・コレクションが取得できるようになった。

#### 長大プレイリスト更新と PipeWire / Bluetooth 計測

- `tst_playback::incrementalPlaylistAppendScalesCleanly`: `1,000 → 2,000` 曲単発追加で `setSongs` **596 µs** に対し `appendSongs` **231 µs**。さらに `LibraryStore::appendPlaylistSongs` により毎回発生していた全配列コピー・全行 `dataChanged`・再ソート/再フィルタを回避し、`ArtworkCache` を LIFO 優先・待機上限 256 件・デコード 16 MB / エンコード 8 MB / 同時 6 本へ拡張。
- PipeWire / Bluetooth HFP 調査: `pactl info` / `pactl list cards` / `pactl list source-outputs` 実測により、`Discord` (`discord-capture`) が `bluez_input` を保持すると `bluez_card.00_7F_1D_8B_50_22` が `headset-head-unit` (`s16le 1ch 16000Hz`) へ切り替わることを確認。Swiftify は入力ストリームを開かず 48kHz stereo 出力のみ行うため、環境側のプロファイル切替が主因と特定（システム設定・Discord 設定は無変更）。

| 範囲 | 結果 |
| --- | --- |
| Rust `spotify-core` (`cargo test --locked --no-default-features --features capi`) | **89 passed**, 0 failed, 2 ignored（ALSA 出力・手動性能試験） |
| Rust `native-audio` (`cargo test --locked`) | **5 + 3 passed**, 0 failed, 3 ignored（実音声デバイス試験） |
| CTest オフスクリーン (`-E '^tst_views$' --parallel 1`) | **17 / 17 Passed**（`tst_playback`・`tst_stats`・`tst_translations`・静的検証 3 種を含む） |
| CTest `tst_views` (隔離 `cage` + `llvmpipe`、`--parallel 1`) | **1 / 1 Passed** (`86.30s`。ディバイダ非表示・フィルタフォーカス維持・IME 未確定文字・Chips 間隔・歌詞文字装飾・キュー D&D・高評価ボタン・アーティスト遷移の回帰を含む) |

実機ログで判明した追加修正（本検証で Rust・CTest・Cage を再実行済み）:
- `spotify-core/src/youtube/transport.rs`: `s.youtube.com/api/stats/playback` が成功時に返す HTTP `204 No Content` をエラー扱いしていたため、`send_allow_no_content` を追加して `204` を正常終了として扱うよう修正。
- `spotify-core/src/youtube/catalogue.rs`: `catalogue_save` も `fetch_album` 経由で日本語ロケールの `"アルバム"` / `"シングル"` ヘッダ正規化を通すようにし、`rating_acknowledged` が `addToToastAction` を伴わない `responseContext` 成功応答を受け入れるよう修正。

未検証（デスクトップ実運用・承認外事項）: 実アカウントへの `recordHistory`（HTTP 204 許容修正後の再確認を含む）・いいね・プレイリスト/履歴書き込み反映、CachyOS 実デスクトップ上での長時間スクロール・Hyprland リサイズ目視確認、Bluetooth 再接続時の実聴確認。将来候補（独立ログイン WebView、YouTube Music コメント・返信表示）はドキュメント化のみで未実装。

### 2026-12-01 追加不具合修正・UX 改善後の検証

`c8946a3` 後の実機フィードバック 9 項目に対応し、同じ CachyOS / Qt 6.12.1 / Rust 1.100.0 環境（Spotify 無効 Release 構成、最大 4 ジョブ、逐次実行）で検証した。

#### 外部歌詞ソース 13 種と実測結果

MusicBeatSP・Metrolist・Refryt の実装と実回線疎通を再調査し、キーレスかつ規約・技術上対応可能な 13 ソースを追加した（個別有効化・優先順位変更・リセット・取得元表示・5秒タイムアウト・429/503 クールダウン・誤照合防止対応）。

| ID | 名称 | 既定 | 同期方式 | 実測・備考 |
| --- | --- | --- | --- | --- |
| `petitlyrics` | PetitLyrics | ON | 単語・行 (`<wsy>`→TTML) | ボカロ・日本語最有力。CJK 文字間の不要スペース除去と 512KB 上限拡張で長尺曲も安定 |
| `lyricsplus` | LyricsPlus (KPoe) | ON | 単語・行 (JSON→TTML) | 健全ミラー 2 系 (`prjktla.my.id`, `binimum.org`) に厳選。カバー曲等も補完 |
| `lrclib` | LRCLIB | ON | 行 (LRC) | オープン DB。曲名表記揺れ検索対応 |
| `netease` | NetEase Cloud Music | ON | 単語・行 (YRC/LRC) | `cloudsearch/pc` + `Cookie: NMTID=` + `song/lyric/v1` で復活。対訳中国語行を自動除去 |
| `qqmusic` | QQ Music | ON | 行 (LRC) | `smartbox_new.fcg`（曲名単独フォールバック付）+ `fcg_query_lyric_new.fcg` |
| `kugou` | Kugou | ON | 単語・行 (KRC/LRC) | KRC (XOR+zlib) の単語同期復号を追加、`flate2` 利用 |
| `paxsenix` | PaxSenix (Apple Music) | OFF | 単語・行 (TTML) | iTunes ゼロ認証検索（CJK 曲は JP ストア自動選択）+ Apple Music TTML |
| `binilyrics` | BiniLyrics | OFF | 単語・行 (TTML) | Allowlist 内 301/302 リダイレクト追従 (`lrc.red/api/v1`) |
| `lrcred` | lrc.red | OFF | 単語・行 (TTML) | `search.json` → `/s/{ISRC}.ttml` |
| `betterlyrics` | BetterLyrics | OFF | 単語・行 (TTML) | キャッシュ済み Apple Music TTML（未キャッシュ 401 は正常ミス扱い） |
| `unison` | Unison | OFF | 単語・行 (TTML/ELRC/LRC) | コミュニティ歌詞（404 は正常ミス扱い） |
| `youtube_captions` | YouTube 字幕 | OFF | 行 (`json3`→LRC) | 再生中 `videoId` の InnerTube `player` 字幕（手動字幕優先・日本語優先） |
| `followlyrics` | FollowLyrics | OFF | 行 (LRC) | HTML 検索・抽出（中華圏・一部邦楽/洋楽向け） |

- **実曲精度検証（`live_lyrics_accuracy_probe`）**: ボカロ 13 曲・J-POP 2 曲・カバー 1 曲・英語 1 曲の計 17 曲に対し、既定 6 ソースで **17/17 同期歌詞取得（うち 16/17 単語同期）**、誤照合 0、全曲で歌詞本文の一致を確認。個別プロバイダー確認でも 11/13 の実通信取得（残り `youtube_captions`・`followlyrics` は単体テスト＋構造検証済み）を確認。
- **対応見送りソースと理由**:
  - **Musixmatch**: `apic.musixmatch.com` が HTTP 403、`apic-desktop.musixmatch.com` がスクレイピング対策の擬似歌詞ハニーポットを返すため不可。
  - **SimpMusic**: 日本リージョンから HTTP 403 Forbidden（地域ブロック）。
  - **Kugeci (酷歌词)**: Cloudflare anti-bot 403 保護（WebView 回避は本プロジェクト方針上不可）。
  - **LiriQo**: タイムアウト超過（>6秒）が常発。
  - **BetterLyrics Portato QQ / PaxSenix Spotify・Musixmatch**: API キー必須（HTTP 401）。直接 QQ Music 等をキーレス対応済み。
  - **Uta-Net / UtaTen / J-Lyric / JOYSOUND / Genius / Megalobiz**: 転載禁止・コピー保護・NXDOMAIN/応答空・廃止かつ時刻同期なし。
  - **CTC Forced Alignment**: 約 1.2GB ONNX モデルと合成アライメントが必要なため対象外。

#### テスト結果

| 範囲 | 結果 |
| --- | --- |
| Rust `spotify-core` (`cargo test --locked --no-default-features --features capi --jobs 4 -- --test-threads=1`) | **91 passed**, 0 failed, 3 ignored（ALSA 出力・性能測定・opt-in 実通信歌詞プローブ） |
| Rust `native-audio` (`cargo test --locked --jobs 4 -- --test-threads=1`) | **8 passed** (5 + 3), 0 failed, 3 ignored（実音声デバイス試験） |
| CTest オフスクリーン (`-E '^tst_views$' --parallel 1`) | **17 / 17 Passed**（`tst_playback` 68 件、`tst_stats` アーティスト統合・ID 永続化、`tst_translations` 等すべて通過） |
| CTest `tst_views` (隔離 `cage` + `llvmpipe`、`--parallel 1`) | **1 / 1 Passed** (`79.99s`。検索縦グリッド・未知曲数フォーマット・YTM「Library Songs」表示を含む) |

未検証（隔離環境では実確認不可、実デスクトップ確認待ち）: タッチパッドの物理ジェスチャー感触・慣性スクロール滑らかさ、Hyprland タイル配置での急激なリサイズ挙動、実アカウントでのマイプレイリスト曲数・統計画面・アーティスト画像・外部歌詞のリアルタイム単語同期の目視確認。

## SABR

独立した試験を継続しており、製品版の Range 入力と依存関係を共有しない。今回のオフライン試験では、ModernTube 由来の組み立てを通した有限 WebM と直接ファイル入力を、4つのシーク点とテンポ 1.0／1.25 倍で比較した。8組すべてで PCM、時計のハッシュ、フレーム数と最終位置が一致した。実機の既存記録では 3 POST が HTTP 200 を返し、約80秒の Opus を Rust と PipeWire で再生した。全曲ストリーミング中の切り替え、ABR、リモートシーク、高音質 774 は未確認。 [SABR の実機記録](youtube-music-cachyos-followup.md)
