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

## ビルドと引き継ぎ

Linux の Qt ビルドには `libsecret-1` のヘッダーと pkg-config が必要。CachyOS では標準の `libsecret` パッケージを使用する。Rustup のツールチェーンで以下を実行できる。

```sh
cargo test --manifest-path spotify-core/Cargo.toml --locked --no-default-features --features capi
cmake -S . -B ../experiments/swiftify-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DENABLE_SPOTIFY=OFF
cmake --build ../experiments/swiftify-build
ctest --test-dir ../experiments/swiftify-build --output-on-failure
```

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

## SABR

独立した試験を継続しており、製品版の Range 入力と依存関係を共有しない。今回のオフライン試験では、ModernTube 由来の組み立てを通した有限 WebM と直接ファイル入力を、4つのシーク点とテンポ 1.0／1.25 倍で比較した。8組すべてで PCM、時計のハッシュ、フレーム数と最終位置が一致した。実機の既存記録では 3 POST が HTTP 200 を返し、約80秒の Opus を Rust と PipeWire で再生した。全曲ストリーミング中の切り替え、ABR、リモートシーク、高音質 774 は未確認。 [SABR の実機記録](youtube-music-cachyos-followup.md)
