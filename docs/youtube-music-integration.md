# Swiftify の YouTube Music 統合

CachyOS の Qt 6.12.1、QCoro 0.13.0、Rustup 1.100.0、Wayland、PipeWire で統合した。通常起動では既存のホーム、検索、アルバム、アーティスト、プレイリストとキューを YouTube Music で使用する。「ローカルファイル」は同じ画面から開く。通信なしでローカル画面から始める場合は `swiftify --local-only`、Spotify 対応ビルドの従来モードは `swiftify --enable-spotify`。

## 接続と実装

Linux でアカウントを接続するには Firefox、ユーザー専用のメモリ上の実行時ディレクトリ、デスクトップの Secret Service が必要。設定の「アカウント」から接続し、開いた専用 Firefox プロファイルで YouTube Music にログインする。画面の手順で付属の一時アドオンを読み込み、接続コードを貼り付けて、引き渡しを承認する。Swiftify はループバック接続の Origin、Host、使い切りトークンと入力サイズを確認し、YouTube Music で認証済みと確認できたセッションを製品用のキーリング項目に保存する。通常の Firefox プロファイルや検証専用のキーリング項目にはアクセスしない。

- カタログは固定した `ytmapi-rs` の型とパーサー、Caya の棚とページ送り、ytmusicapi の開始・終了時刻の処理を利用する。カタログ、プレーヤー、音声の通信は一つの reqwest クライアントを共有する。認証ヘッダーは Music の API と初期取得に限る。CachyOS の検証環境で HTTP/2 のストリームがステータス受信前に切断されたため、製品のクライアントは HTTPS の HTTP/1.1 を使用する。
- 再生は WEB_REMIX が提示する音声形式を Rust で解決する。Caya と ytm-rs 由来の EJS は `rquickjs 0.14.0` に統一した。実行時間、ヒープ、スタック、待ち行列を制限し、ワーカーはアイドル時に終了する。ディスクに保存するのは公開プレーヤーに対応する検証済みの抽出ソースだけ。認証情報や署名済み URL、QuickJS バイトコードは保存しない。
- Sonora の範囲入力の設計を参考に、音声を既存の Rust デコーダーと DSP に直接渡す。各入力は最大 8 個の 64 KiB ブロックを保持する。AAC では提示された索引範囲を先行取得する。再シークは同じ音源の索引とブロックを共有する。通信とバッファは再生やシークの世代に合わせて破棄できる。CDN が明示的に拒否した入力は打ち切る。
- 次曲のプレーヤー処理、先頭ブロックと必要な索引を先読みする。現状の曲送りは既存キューの終端通知から次曲の再生を要求する。デバイスコールバックでのサンプル連続切り替えは今後の作業。
- 行の開始・終了時刻は既存の再生時計に接続した。Enhanced LRC と TTML の単語同期は既存のローカル再生経路で利用できる。YouTube Music からの単語時刻は未確認。

上流の著作権表示はインストール時のライセンス一覧にも含まれる。 [抽出器の出典](../spotify-core/src/youtube/resolver_assets/NOTICE.md) [カタログの出典](../spotify-core/src/youtube/catalogue-NOTICES.txt)

## 歌詞の設定

「設定」→「再生」→「歌詞」の「LRCLIB で歌詞を補完」を有効にすると、再生時に YouTube Music が歌詞なしを返したときか、プレーン歌詞だけを返したときに検索する。既定は無効。LRCLIB に送るのは曲名、アーティスト名、取得できたアルバム名、曲の長さ。大文字小文字と空白を正規化して曲名・歌手・取得できたアルバム名を照合し、曲長差が2秒以内の結果を使う。利用できる行同期を優先し、同期歌詞が得られなければ既に取得した YouTube Music の歌詞を表示する。元の歌詞がなく照合済みの LRCLIB プレーン歌詞がある場合は、その歌詞を表示する。YouTube Music の要求が認証エラーや拒否で終わった場合は外部検索を行わない。表示した歌詞の取得元は歌詞パネルの末尾に出る。 [LRCLIB API](https://lrclib.net/docs#get-lyrics-with-a-tracks-signature)

メイン画面の歌詞パネルは左端のつまみをドラッグして広さを変えられる。つまみにフォーカスして `←` で広げ、`→` で狭められる。設定値は256〜640論理 px の範囲で保存し、狭いウィンドウでは設定値を維持したまま表示幅を調整する。キューの幅は従来の固定値を使う。

実装の入口は [`PlaybackController::runLoadLyrics`](../src/playback/PlaybackController.cpp)、[歌詞の解析](../src/playback/Lyrics.cpp)、[LRCLIB クライアント](../spotify-core/src/youtube/lrclib.rs)。C ABI の共通カタログ要求 `fallback_lyrics` に `title`、`artist`、`album`、`durationMs` を渡すと、照合済みの `syncedLyrics` と `plainLyrics` が返る。クライアントは共通の HTTPS トランスポートから、YouTube Music の認証情報を付けずに固定ホストへ4秒上限の検索を送る。幅調整の入口は [メイン画面の `lyricsWidthDivider`](../qml/Main.qml) と [設定の保存](../src/app/Settings.cpp)。

過去の匿名 C ABI 実通信で、公開曲 `2I7jzPJQSfc`（和楽器バンド「深海少女」、アルバム「ボカロ三昧」、214,000 ms）の標準歌詞は43行のプレーン形式で、同じ録音の LRCLIB 応答に行同期があった。認証済みの製品 UI で設定を切り替えた後の表示は未検証。実機試験を再開する場合はこの曲を使い、設定が無効なときの標準歌詞、有効にした後の「LRCLIB」の出典と同期ボタン、再起動後の幅と設定の復元を確認する。取得結果はサービスに依存するため、曲 ID、表示の状態と出典を記録し、歌詞本文とアカウント情報を保存しない。

## ビルドと引き継ぎ

Linux の Qt ビルドには `libsecret-1` のヘッダーと pkg-config が必要。CachyOS では標準の `libsecret` パッケージを使用する。Rustup のツールチェーンで以下を実行できる。

```sh
cmake -S . -B ../experiments/swiftify-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DENABLE_SPOTIFY=OFF
CARGO_BUILD_JOBS=4 cmake --build ../experiments/swiftify-build --parallel 4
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

| 範囲 | 結果 |
| --- | --- |
| CTest | 18件通過。内訳はオフスクリーン17件と、隔離したソフトウェア描画の `tst_views`。`tst_views` の内部では176件通過、macOS のメニューバー1件をスキップ。幅調整と旧来の狭幅レイアウトの回帰を含む。 |
| Rust コア | 77件通過。ALSA 出力を要するテストと、明示実行の性能測定の計2件を既定どおり除外。LRCLIB の曲・版の照合と無効入力を含む。 |
| ネイティブ音声 | 8件通過。出力デバイス依存の3件を既定どおり除外。 |

未検証は、認証済みの製品 UI での LRCLIB 取得と出典表示、実デスクトップでの幅調整・拡大率ごとの操作性、代替歌詞の同期精度。以前の匿名 C ABI で確認した単曲の実通信は参考記録とする。実デスクトップの GUI 操作、GPU を使う実機試験とフリーズ再現はこの作業では実施していない。

## SABR

独立した試験を継続しており、製品版の Range 入力と依存関係を共有しない。今回のオフライン試験では、ModernTube 由来の組み立てを通した有限 WebM と直接ファイル入力を、4つのシーク点とテンポ 1.0／1.25 倍で比較した。8組すべてで PCM、時計のハッシュ、フレーム数と最終位置が一致した。実機の既存記録では 3 POST が HTTP 200 を返し、約80秒の Opus を Rust と PipeWire で再生した。全曲ストリーミング中の切り替え、ABR、リモートシーク、高音質 774 は未確認。 [SABR の実機記録](youtube-music-cachyos-followup.md)
