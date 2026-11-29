# CachyOS のフリーズ記録（2026-11-29）

Swiftify の歌詞機能を開発中、利用者から 11:09 頃に PC 全体が操作できなくなり、TTY と Magic SysRq に応答がなかったため強制再起動したと報告があった。以下は前回起動の journal、コマンド実行記録、Ninja のジョブ記録を突き合わせた結果。時刻は JST。

| 時刻 | 確認できた事実 |
| --- | --- |
| 11:01:53〜11:03:16 | 通常のデスクトップで Swiftify を起動し、AT-SPI と MPRIS で試験用プロセスを操作。内蔵スピーカーで利用者が聴取でき、一時停止後に `SIGTERM` で終了した。対象 PID は `258119`。 |
| 11:05:04〜11:07:46 | UI 担当のサブエージェントが `cmake --build … --target tst_views tst_settings swiftify --parallel 5` を実行し、終了コード `0`。 |
| 11:07:57〜11:08:42 | 同エージェントは隔離した D-Bus とヘッドレス Wayland の Cage で `swiftify --local-only` を2回起動し、幅設定と再起動後の復元を確認。試験の Cage は `pixman`、描画はソフトウェア指定。11:08:09 の別の Qt テストは `QSG_RHI_BACKEND=vulkan` で初期化に失敗した。 |
| 11:07:57〜11:08:51.977 | 主セッションで `cmake --build ../experiments/swiftify-build --parallel 8` を実行し、終了コード `0`。Rust のコンパイルと別の `cargo test`、Ninja の並列処理とヘッドレス Qt テストが一部重なった。Ninja の最大同時ジョブ数は8。 |
| 11:09:01.243 | 作業用の製品バイナリ `experiments/swiftify-build/swiftify` の新しい PID `266236` が、Qt のポータル登録エラーを記録した。journal の `_CMDLINE` は実行ファイルの絶対パスのみ。 |
| 11:09:06.905、11:09:08.457 | 同じ PID が AT-SPI の `GetApplicationBusAddress` 警告を記録した。同じ警告は先行の製品試験にもあった。 |
| 11:09:10.034 | 前回起動で保存された journal の最終行。カーネルの最終行は 11:08:30.604 の通常のファイアウォール記録だった。 |
| 11:18:38 | 次の起動。journald は前回のシステム・ユーザー journal を異常終了または破損と判定して置換した。 |

実デスクトップでの Hyprland 操作は、それ以前の `hyprctl -j clients` と `hyprctl -j activewindow` による状態取得と、試験用 PID を指定したキー操作だった。`grim` はインストール有無を調べており、監査した履歴に撮影コマンドは見つからなかった。音声担当サブエージェントの観測は 11:03 頃までの PipeWire と MPRIS。11:09 の PID を起動したコマンド、環境変数、GPU の使用状況は復元できなかった。11:19 の起動試行は再起動後で、試験用の一時ディレクトリがなく、シェルの出力ファイルを開く段階で終了した。

**原因は未特定。** 直前の記録に NVIDIA Xid、GPU リセット、OOM、パニック、SysRq、正常終了は確認できなかった。NVIDIA の起動時警告は前後の起動で同様に出ていた。並列処理の重複は確認できたが、当時の RSS・PSS、システムのメモリ負荷は記録されていない。journal の途切れがあるため、GPU、メモリ、カーネル、アプリのいずれの関与もこの証拠だけでは判断できない。

前回起動が `-1` の環境での読み取りコマンド。再起動が増えた場合は `--list-boots` で 2026-11-29 06:45:11 頃に始まった起動を選ぶ。

```sh
journalctl --list-boots --no-pager
journalctl -b -1 _PID=266236 --no-pager -o short-iso-precise
journalctl -b -1 -k --since '2026-11-29 10:45:00' --until '2026-11-29 11:09:11' --no-pager -o short-iso-precise
```

フリーズ後の歌詞機能の検証は最大4ジョブのビルドと逐次のテストを使用した。実デスクトップの操作、GPU を使う実機試験、フリーズの再現は対象外とした。歌詞機能の状態、試験方法と残項目は統合記録を参照。 [ビルドと引き継ぎ](../youtube-music-integration.md#ビルドと引き継ぎ)
