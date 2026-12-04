# Hyprland のワークスペース移動後に描画が止まる場合の診断

## 実機で確認されている症状

CachyOS の Hyprland で Swiftify 自体を別ワークスペースへ移すと、ウィンドウサイズが同じ場合にも表示異常が続く。表示の背後にあるボタンは反応し、別のワークスペースに切り替えて戻ると表示は復旧する。手動リサイズと隣のウィンドウ追加によるリサイズでは発生していない。同一ワークスペース内の位置移動は比較試験に含める。

2026-12-04 の報告では、同じ移動で Kitty にも同様の停止が起きる。ChatGPT のデスクトップアプリ、Mission Center、Firefox では起きない。[アプリ別の実装比較](#アプリ別の実装比較)のとおり、ネイティブ Wayland のクライアントが Hyprland から受け取る状態は同じで、受け取った後の反応が異なる。

前回の約455〜460 msはフォーカスを持たないウィンドウに対するタイル拡大時の記録で、旧版と当時の修正版の両方で観測された。今回報告された持続的な表示異常の箇所は、下の手順で入力イベントからコンポジターの提示までを突き合わせて確認する。 [前回の監査](history/audits/2026-12-02.md)

## ソースから確認した描画経路

- Hyprland 0.57.2 はウィンドウを移動した後にワークスペースの可視性から `suspended` を更新する。`xdg_toplevel` v6 以上では、寸法変更がなくても `configure` に状態が含まれる。ワークスペース切り替えでも同じ状態の再計算が走る。 [Hyprland の移動と状態更新](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L29-L94) · [XDG Shell の状態送信](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp#L460-L493)
- Qt 6.12.1 は `suspended` 状態をウィンドウの expose 判定に使う。保留された Wayland フレームコールバックのタイムアウトも expose を解除する経路を持つ。スレッド型 Qt Quick は expose の解除・復帰でウィンドウの描画状態とスワップチェーンの準備状態を更新する。 [Qt XDG Shell](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshell.cpp#L424-L455) · [Qt Wayland のコールバックと expose](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L851-L905) · [Qt Quick の render loop](https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/scenegraph/qsgthreadedrenderloop.cpp#L1230-L1267)
- Qt の QTBUG-149232 は、コールバックタイムアウト後に未露出のウィンドウのコミット済みバッファを早期再利用し、更新が止まるケース。対応コミットは `v6.12.1` のソースに含まれる。CachyOS のストック Qt で再発する際は、Qt のビルドと実際に読み込まれたプラットフォームプラグインを記録する。Hyprland #16160 は別ワークスペースへ移したウィンドウの隣のタイルに 200〜400 ms の残像が出た報告で、比較対象の症状・構成は異なる。 [Qt 修正](https://github.com/qt/qtbase/commit/54c517de3263f505a905be39a92978f304edda84) · [Hyprland #16160](https://github.com/hyprwm/Hyprland/issues/16160)
- `d056168` のレイアウト修正は論理ビューポート、ポップアップ、パネルと没入画面の幾何を変更した。通常ウィンドウの `visible`・最小化判定、Qt の描画ループ、Wayland サーフェスの制御には変更がない。上流の `QSG_TRANSIENT_IMAGES` と縮小した画像アトラス、`AppController::releaseMemory()` の `releaseResources()` 呼び出しはそれ以前から存在する。没入画面のレイヤーとシェーダーは画面遷移中に動作する。アプリの画面遷移で再現性が変わるなら、`onScreen`、ズーム、没入表示、直前のナビゲーションを比較する。 [レイアウト修正](https://github.com/kazaminosuke/swiftify/commit/d056168a4bc1ec976b1a011f55cd9a4a1d8f8b5c)
- 2026-12-03 の静的調査では、`AppController::releaseMemory()` の `releaseResources()` が非表示のワークスペースで Scene Graph を破棄する、という仮説を検討した。Qt 6.12.1 の `QSGRenderThread::invalidateGraphics()` は、永続 Scene Graph（既定）では何も破棄せずに戻る。このため、この経路は持続的な異常の原因から外した。`SWIFTIFY_TRACE_RENDERING=1` の処理は、カウンターを atomic で更新し、ウィンドウを GUI スレッドでだけ読む。描画頻度は変えない。 [全体監査](history/audits/2026-12-03.md)

## 隔離試験

`tools/wayland-render-probe` は標準の `QQuickView` と色を変える操作だけで動く。起動時の `--check-remap` は明示的な hide、再表示、再描画を試験する。Sway の試験では、同じ出力のワークスペース 1→2→1 へ一つのタイルを移し、移動前後でウィンドウ ID、幅、高さが同じことを確認する。コンポジター画像で入力前の色が維持され、Space 入力で色が変わることを確認する。製品モードでは `Ctrl+=` でズームし、コンポジター画像の差分を確認する。

```bash
cmake -S tools/wayland-render-probe -B /tmp/swiftify-qt-probe -DCMAKE_BUILD_TYPE=Release
cmake --build /tmp/swiftify-qt-probe --parallel 2

# sway, swaymsg, grim, wtype, jq, ImageMagick 7, Qt Wayland が必要
run=$(mktemp -d)
bash tools/wayland-render-probe/headless-sway.sh probe "$run/minimal" \
  /tmp/swiftify-qt-probe/swiftify-render-probe
QT_QUICK_BACKEND= QSG_RHI_BACKEND=opengl LIBGL_ALWAYS_SOFTWARE=1 \
  bash tools/wayland-render-probe/headless-sway.sh probe "$run/minimal-rhi" \
    /tmp/swiftify-qt-probe/swiftify-render-probe
bash tools/wayland-render-probe/headless-sway.sh swiftify "$run/integration" \
  /absolute/path/to/integration/swiftify --local-only
```

Wayland セッション内で hide・再表示だけを確認するには、`launch.sh` に最小アプリの実行ファイルと `--check-remap` を渡す。

クラウドは Debian 13、Sway 1.10.1（wlroots 0.18）、Qt 6.12.1。Sway は pixman を使用し、最小アプリは Qt Quick の software と OpenGL RHI（Mesa のソフトウェア描画）で確認した。明示的な hide・再表示では expose の解除・復帰と再描画を確認した。同サイズのワークスペース移動ではコンポジターのタイル寸法が `960×600` のまま両方向で色を維持し、Space 入力の新しい色が画面に出た。クライアントは別ワークスペースへ移した直後も `visible=true` で、移動先への切り替え前に `exposed=false`、切り替え後に `exposed=true` を観測した。 [Qt Quick 試験コード](../tools/wayland-render-probe/headless-sway.sh)

Sway 1.10.1 と現行の master は `xdg_toplevel.suspended` を送らない（`set_suspended` の呼び出しがない）。Qt 6.12.1 で `visible=true` のまま `exposed=false` になる経路は、`suspended`、未設定の `configure`、フレームコールバックのタイムアウトの三つ。このため Sway での `exposed=false` はタイムアウトによるもので、CachyOS の Hyprland の停止とは経路が異なる。クラウドの Sway では今回の停止は再現できない。

上流の公開 Linux バイナリ `v0.26.0` と内蔵 Qt 6.12.0 は、起動済みの隔離 Sway 上で同サイズのワークスペース移動を往復し、両方向で `Ctrl+=` のズームがコンポジター画像に反映された。Sway も同時に起動した試行では、上流が最初の `configure` を受け取ってから内容のバッファをコミットする前に試験がタイムアウトした。ソース比較には別途 `upstream/main` を使った。 [上流リリース](https://github.com/swiftify-org/swiftify/releases/tag/v0.26.0)

同じクラウドで、基準の `73883d3` と今回の Spotify 無効 Release の製品バイナリを Qt 6.12.1・Mesa ソフトウェア OpenGL で試した。両方とも最初の `configure` に応答してから初回の内容バッファをコミットする前に、ウィンドウの表示待ちがタイムアウトした。新版の診断では `expose` と Scene Graph 初期化が記録され、最初の同期・描画・swap は観測できなかった。製品のワークスペース移動試験は開始条件に達しなかった。これはアプリが一度描画された後に発生する CachyOS の報告とは異なる段階の観測。

## CachyOS での比較

同じモニター・拡大率・Qt バージョンで、一度に一つの版を起動する。比較順は Qt Quick 最小構成、上流 `upstream/main`（調査時 `5826ce9`）、`d056168^`（前回修正前）、`73883d3`（今回の基準）、今回の `integration`。ビルドには独立した worktree と出力ディレクトリを使う。フォークは `-DENABLE_SPOTIFY=OFF -DCMAKE_BUILD_TYPE=Release` でビルドし、`--local-only` で起動する。上流は同じ Qt で通常構成をビルドし、初回画面で試す。上流の配布バイナリを使った場合はタグと内蔵 Qt のバージョンを別に記録する。

```bash
revisions=$(mktemp -d)
git worktree add --detach "$revisions/before-layout" d056168^
git worktree add --detach "$revisions/baseline" 73883d3
cmake -S "$revisions/baseline" -B "$revisions/baseline-build" \
  -DENABLE_SPOTIFY=OFF -DCMAKE_BUILD_TYPE=Release
cmake --build "$revisions/baseline-build" --parallel 4

run=$(mktemp -d)
hyprctl version >"$run/hyprland-version.txt"
pacman -Q qt6-base qt6-declarative qt6-wayland hyprland >"$run/packages.txt"
hyprctl -j monitors >"$run/monitors.json"
bash tools/wayland-render-probe/launch.sh "$run/current" \
  /absolute/path/to/integration/swiftify --local-only
```

起動コマンドは新規の XDG 設定・キャッシュ・データと独立した D-Bus を使う。`WAYLAND_DISPLAY` と `XDG_RUNTIME_DIR` は現在の Hyprland セッションから継承する。最小構成も同じランチャーから起動し、以前の版には Qt 自体の Scene Graph と Wayland のログを使う。必要に応じて `QT_LOGGING_RULES='qt.scenegraph.general=true;qt.scenegraph.renderloop=true;qt.qpa.wayland.backingstore=true;swiftify.render.trace.info=true'` をランチャーの前に設定する。

1. 空の試験用ワークスペースで、対象ウィンドウの PID・アドレスと移動前の `size` を `hyprctl -j clients` で確認する。移動前、移動直後、入力、復旧の順に `date +%s%3N` で時刻を記録する。
2. 空の試験用ワークスペースへウィンドウを移す。通常の移動と、`hyprctl dispatch movetoworkspacesilent "<移動先番号>,address:<ウィンドウアドレス>"` で移動してから追う操作を別の試行にする。移動後にも同じ `size` を確認する。フローティングの位置移動と手動リサイズを対照にする。 [Hyprland のディスパッチャー](https://wiki.hypr.land/Configuring/Dispatchers/)
3. 画像が崩れたら、最小構成では Space、製品では設定を開くボタンや `Ctrl+,` など、表示を変える操作を一度だけ試す。実際の画面は `grim` のスクリーンショットで記録する。画面切り替えで復旧する前後を別々に撮り、入力時刻と対応させる。
4. アプリ内の `expose`、`update`、`sync`、`render`、`swap` と、対象 `wl_surface` の `frame`、`wl_callback.done`、`attach`、`damage`／`damage_buffer`、`commit` を比較する。`frameSwapped` は Qt 側の指標なので、画面への提示はコンポジター画像で確認する。Wayland の出力は `WAYLAND_DEBUG=client` がプロトコルをそのまま記録する。ログを共有する場合はローカル環境と入出力に由来する識別情報を確認する。
5. 最小構成と製品の通常描画で比較した後は、同じ症状が繰り返せる場合に `QSG_RENDER_LOOP=basic`、`QT_QUICK_BACKEND=software`、`QT_QPA_PLATFORM=xcb` を一つずつ変えて経路を絞る。`xcb` 比較には XWayland が必要。差が出ても既定設定には反映せず、Wayland、Qt Quick、描画バックエンドのどの経路で変化するかを記録する。

```bash
rg 'swiftify\.render\.trace|xdg_(surface|toplevel)#[0-9]+\..*configure|wl_surface#[0-9]+\.(frame|attach|damage|damage_buffer|commit)\(|wl_callback#[0-9]+\.done\(' \
  "$run/current/client.log"
```

見るべき分岐は、復帰側の `configure` と `expose` が届くか、入力後に Qt の同期と swap が増えるか、`damage` と `commit` を受けたコンポジターが表示を更新するかの三点。2026-12-04 に既存の実機ログでこの三点を確認した。結果は次節に記す。Hyprland のどの経路で `suspended` が残るかは未検証。

## 実機ログの再確認（2026-12-04）

対象は 2026-12-03 の 22:11 と 22:13（JST）に `launch.sh` で取得したローカルのログ。リポジトリには含めない。環境は CachyOS、Hyprland 0.57.2（Lua 設定）、システムの Qt 6.12.1。22:13 の試行では、`WAYLAND_DEBUG=client`、`qt.qpa.wayland.backingstore`、Swiftify の描画トレースを同時に記録した。Hyprland は `xdg_wm_base` v7 を広告し、Qt は v6 で結合した。どちらもネイティブ Wayland の接続。 [Hyprland の広告版](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/managers/ProtocolManager.cpp#L202) · [Qt の結合版](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshellintegration.cpp#L18)

### 状態配列の読み方

`WAYLAND_DEBUG` は `xdg_toplevel.configure` の状態配列をバイト長でしか表示しない（1 状態 4 バイト）。Hyprland 0.57.2 は v2 以上のトップレベルに tiled の 4 状態を常に付け、マップ時に `maximized` を加える。以後の最大化の変更はクライアントに伝えない。このため、マップ前の最初の `configure` は `array[16]` になる。マップ後は次のように読める。 [tiled の付与](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp#L180-L185) · [マップ時の maximized](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp#L564-L567) · [最大化を伝えない処理](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/WaylandBackend.cpp#L339-L349)

| 配列 | 状態数 | 内容 |
| --- | --- | --- |
| `array[20]` | 5 | tiled ×4、`maximized` |
| `array[24]` | 6 | 上記と `activated`、または上記と `suspended` |
| `array[28]` | 7 | 上記と `activated`、`suspended` の両方 |

`array[24]` の二通りは、直後の Qt の反応（`exposed` と `active` の変化）で区別した。`resizing` と `fullscreen` は、操作の内容と寸法から外した。配列の中身を直接読んだ記録ではない。Qt 6.12.1 は `qt.qpa.wayland` のデバッグ出力に `suspended` の値を書くが、今回のログではこの分類を有効にしていなかった。 [Qt のデバッグ出力](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshell.cpp#L186-L190)

### 16 秒の停止（22:13 の試行）

時刻は `WAYLAND_DEBUG` の UTC 表示（JST は 9 時間後）。

| 時刻 | Wayland | Qt・Swiftify の記録 | 解釈 |
| --- | --- | --- | --- |
| 13:13:29.950 | `configure(952, 1149, array[24])` | 7 ms 後に ack、`exposed=false`、`deactivate` | 移動で `suspended` が付き、`activated` が外れた |
| 13:13:29.981 | `configure(952, 1149, array[28])` | `activate`、`exposed=false` のまま | 約 30 ms 後にフォーカスが戻り、`activated` と `suspended` が同時に付いた |
| 13:13:30.513〜38.478 | 寸法だけが変わる `configure`（1900×1145、1904×1149、945×1145、952×1149）が `array[28]` のまま続く | ack とコミットだけ。`update`／`sync`／`render`／`swap` は 698／709／709／709 で止まる | タイルとして配置が変わっても `suspended` が外れない |
| 13:13:38.793〜45.640 | `array[24]` と `array[28]` が交互に届く | 45.464 にキー入力。`active=true`、`exposed=false` | フォーカスの出入りはあるが、`suspended` は残る。入力は届くが描画しない |
| 13:13:46.008 | `configure(945, 1145, array[24])` | 1 ms 後に `exposed=true`、3 ms 後に同期・描画・swap が再開。46.018 に `activate` | ワークスペースの切り替えで `suspended` が外れ、すぐ復帰した |

- `exposed=false` は 13:13:29.958 から 13:13:46.009 までの 16.05 秒続いた。この間 `visible=true` のままだった。
- 停止直前の最後のフレーム（952×1149 のバッファ）は、`suspended` を含む `configure` を受けた後に描かれた。そのフレームコールバックは 6 ms 後（13:13:29.964）に返った。Hyprland は `suspended` を送った直後もこのサーフェスを描画していた。
- 停止中の 20 回の `ack_configure` ごとに、Qt は `wp_viewport.set_destination` と `commit` だけを送った。`attach` と `frame` は 0 回。指定先は 945×1145〜1904×1149 の間で変わり、最後のバッファが拡大・縮小されて表示される。持続的な「崩れた表示」はこれで説明できる。未露出のウィンドウでも ack をコミットする処理は Qt の `602fa3f` に由来し、6.12.1 の `applyConfigure()` にある。 [Qt 602fa3f](https://github.com/qt/qtbase/commit/602fa3f3370690f6d197dfe37e57aa3648ea751b) · [applyConfigure](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L724-L746)
- `qt.qpa.wayland.backingstore` は有効だったが、タイムアウトを示す `Didn't receive frame callback in time` は 0 件だった。停止はフレームコールバックのタイムアウト（QTBUG-149232 の経路）ではなく、`suspended` による expose の判定で起きている。
- 停止中と復帰時に Swiftify のコードは介在しない。`WindowTuner` は macOS だけで動き、`releaseResources()` の経路は前回除外した。

### ほかの停止と前回の遅延との違い

- 22:13 の試行の直前の移動（13:13:28.697）でも `exposed=false` になったが、0.39 秒後の `configure` で `suspended` が外れて通常どおり復帰した。移動のたびに `suspended` が残るわけではない。
- 22:11 の試行（描画トレースのみ）では、`active=true` のまま `exposed=false` が 2.87 秒続いた区間と、ウィンドウが非表示になるまで 9.69 秒続いた区間がある。プロトコルのログがないため、`suspended` かタイムアウトかは区別できない。
- 前回の約 455〜460 ms は、フォーカスを持たないタイルの拡大で新しい寸法のフレームが遅れた記録で、描画は続いていた。今回は描画要求そのものが止まり、`suspended` が外れるまで再開しない。別の現象として扱う。

## アプリ別の実装比較

Hyprland 0.57.2 は、`xdg_wm_base` v6 以上で結合したネイティブ Wayland のクライアントに同じ `suspended` を送る。XWayland のウィンドウには送らない（X11 側の `setSuspended()` は何もしない）。影響の有無は、受け取った状態への反応で分かれる。 [X11 側の処理](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/X11Backend.cpp#L377-L379)

| アプリ | 確認した版と経路 | 結合する版 | `suspended` を受けたとき | 描画の再開条件 | 報告 |
| --- | --- | --- | --- | --- | --- |
| Swiftify | Qt 6.12.1 の QtWaylandClient | v6（ログで確認） | `isExposed()` が false になり、Qt Quick の描画ループと `frame` 要求が止まる | `suspended` を外す次の `configure` だけ | 発生（ログで確認） |
| Kitty | 0.51.1 の独自 GLFW。既定でネイティブ Wayland | v6 まで | 0.35.0 から、隠れたウィンドウとして描画を飛ばす | 同上 | 発生（報告。この端末のログは未取得） |
| ChatGPT デスクトップ | Electron／Chromium。導入形態と版は未確認で、Chromium 158.0.8127.89 のソースで確認 | Wayland 接続時は v6 まで | 状態を保持するが、既定では描画を止めない。使うのは外部 BeginFrame（既定で無効）と、画面キャプチャ中にコミットを省く処理だけ | 止まらない | 発生しない（報告） |
| Firefox | 161.0.1。GTK3 3.24.52 を経由 | GTK3 を wayland-protocols 1.32 以上でビルドした場合だけ v6、それ以外は v2 | GTK3 が「完全に隠れた」可視性イベントに変換し、Firefox はコンポジターを一時停止する | `suspended` の解除、または GTK の expose イベント | 発生しない（報告。復帰した経路は推定） |
| Mission Center | 1.2.0。GTK4 4.24.2 | v7 | `GtkWindow:suspended` プロパティを更新するだけ。アプリはこのプロパティを使っていない | 止まらない | 発生しない（報告） |
| XWayland のウィンドウ | — | — | 受け取らない | — | 対象外 |

- Kitty は Swiftify と同じく、`suspended` を描画停止の条件にして、自力で戻る経路を持たない。 [状態の適用](https://github.com/kovidgoyal/kitty/blob/v0.51.1/glfw/wl_window.c#L892-L938) · [隠れたウィンドウの判定](https://github.com/kovidgoyal/kitty/blob/v0.51.1/glfw/wl_window.c#L1958-L1964) · [描画の省略](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/child-monitor.c#L1191-L1196) · [導入コミット](https://github.com/kovidgoyal/kitty/commit/849dcd424db630dcac345874d2bc3665f04276c1)
- Chromium は `suspended` を保持するが、既定の構成では描画を続ける。外部 BeginFrame は既定で無効で、画面キャプチャ中だけ、フレームコールバックを待たずにフレームを処理する。 [状態の解析](https://github.com/chromium/chromium/blob/158.0.8127.89/ui/ozone/platform/wayland/host/xdg_toplevel.cc#L250-L253) · [suspended の利用箇所](https://github.com/chromium/chromium/blob/158.0.8127.89/ui/ozone/platform/wayland/host/wayland_frame_manager.cc#L1101-L1130) · [外部 BeginFrame の既定値](https://github.com/chromium/chromium/blob/158.0.8127.89/ui/base/ui_base_features.cc#L146-L147)
- Firefox は、可視性イベントが「隠れていない」になるか、GTK の expose イベントを受けると、一時停止を解く。矛盾した状態の間にも GTK3 が expose イベントを出すため止まらない、という説明は推定で、実際の結合版と合わせて未確認。 [GTK3 の変換](https://gitlab.gnome.org/GNOME/gtk/-/blob/3.24.52/gdk/wayland/gdkwindow-wayland.c#L1759-L1770) · [GTK3 の結合版](https://gitlab.gnome.org/GNOME/gtk/-/blob/3.24.52/gdk/wayland/gdkdisplay-wayland.c#L53-L57) · [Firefox の可視性処理](https://github.com/mozilla-firefox/firefox/blob/FIREFOX_161_0_1_RELEASE/widget/gtk/nsWindow.cpp#L3564-L3570) · [expose での復帰](https://github.com/mozilla-firefox/firefox/blob/FIREFOX_161_0_1_RELEASE/widget/gtk/nsWindow.cpp#L2194-L2203) · [コンポジターの一時停止](https://github.com/mozilla-firefox/firefox/blob/FIREFOX_161_0_1_RELEASE/docshell/base/CanonicalBrowsingContext.cpp#L2077-L2102)
- GTK4 は状態をプロパティとして公開するだけで、描画を止めるかはアプリが決める。GTK4 の Resources は `suspended` で更新を止めていたため Hyprland で止まる報告があり、更新停止を無効にする起動オプションを追加した。 [GTK4 の状態解析](https://gitlab.gnome.org/GNOME/gtk/-/blob/4.24.2/gdk/wayland/gdktoplevel-wayland.c#L774-L775) · [プロパティの更新](https://gitlab.gnome.org/GNOME/gtk/-/blob/4.24.2/gtk/gtkwindow.c#L4847-L4851) · [Resources #672](https://github.com/nokyan/resources/issues/672) · [Resources PR #679](https://github.com/nokyan/resources/pull/679)

## Qt の判定（6.12.1）

- `suspended` は Qt 6.7.0 の `af481fc` から `QWindow::isExposed()` に反映される。6.12.1 の `QWaylandXdgSurface::isExposed()` は `suspended` なら必ず false を返し、`calculateExposure()` がそれを使う。`activated` や実際に描画されているかは見ない。 [Qt af481fc](https://github.com/qt/qtwayland/commit/af481fc79b93c7fa3ad6f4b6ad061f1812a39a29) · [isExposed](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshell.cpp#L424-L437) · [calculateExposure](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L1605-L1620)
- 未露出になると、Qt Quick の threaded render loop は描画を止め、更新要求を描画に回さない。`frame` 要求も出さないため `wl_callback.done` が届かず、Qt が自力で露出に戻る契機がない。 [Qt Quick の render loop](https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/scenegraph/qsgthreadedrenderloop.cpp#L1230-L1267)
- フレームコールバックのタイムアウト（既定 100 ms、`QT_WAYLAND_FRAME_CALLBACK_TIMEOUT`）で未露出になった場合は、次の `done` で露出に戻る。`suspended` の経路には対応する復帰処理がない。 [タイムアウト](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L1737-L1760) · [done での復帰](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L876-L882)
- 未露出でも `configure` に ack とコミットを返す。寸法が変わると `wp_viewport` の指定先だけが更新され、古いバッファが伸縮される。 [ビューポートの更新](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L567)

## Hyprland の `suspended` 更新（0.57.2）

- 判定は `updateSuspendedStates()` の一か所にある。ウィンドウが非表示か、ワークスペースがないか、ワークスペースが非表示なら `suspended` にする。描画するかどうかの判定（`shouldRenderWindow()`）とは別の条件で、フォーカスも見ない。 [判定](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L29-L36) · [描画の判定](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/Renderer.cpp#L234)
- 再計算は、ウィンドウの移動、`changeWorkspace()`、モニター関連の処理、配置の確定など、決まった時点でだけ行う。ワークスペースの `setVisible()` は値を書くだけで、フォーカスの変更も再計算しない。 [移動時](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L88) · [切り替え時](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp#L1422) · [setVisible](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/workspace/HLWorkspace.cpp#L70-L72) · [フォーカス](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/FocusState.cpp#L98)
- `changeWorkspace()` は対象を表示にしてから再計算する。ただし、対象がすでにモニターの現在のワークスペースなら、何もせずに戻る。`activateWorkspace()` はその後で `setVisible(true)` を設定するが、再計算はしない。現在のワークスペースだけが先に更新される経路があれば、表示と `suspended` が食い違ったまま残る。 [早期の戻り](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp#L1342-L1343) · [activateWorkspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/state/workspace/LifecyclePolicyAdapter.cpp#L152-L161)
- 状態の送信は PR #14227 から、同じイベントループ内の変更を一つの `configure` にまとめる。`CWindow` は送った値を保持し、同じ値なら送らない。 [送信の集約](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp#L460-L494) · [送信値の保持](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/Window.cpp#L731-L737)
- Lua 設定の `hl.dsp.window.move` は既定で移動先を追う。ソースから追うと、追従する移動では状態がまとまり、`suspended` を含まない一つの `configure` になるはず。ログでは `suspended` を含む移動の `configure` と、フォーカスが戻る `configure` が約 30 ms 離れて届いた。実際の操作が静的に追った経路と違うか、別の経路が介在している。 [Lua の移動](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/lua/bindings/LuaBindingsDispatchers.cpp#L838-L846) · [移動の処理](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L383-L438)

## 既存の不具合と解決事例

| 事例 | 状態 | 内容と原因 | 修正 | 収録版 | 今回への当てはめ |
| --- | --- | --- | --- | --- | --- |
| [Hyprland #4287](https://github.com/hyprwm/Hyprland/issues/4287) | 解決（2023-12-28） | `suspended` が付いたまま外れず、クライアントが描画を止める | [f9c13b6](https://github.com/hyprwm/Hyprland/commit/f9c13b614c780c45933440ddecaaa57cc5f1cc12) 状態送信の修正 | v0.34.0 | 同じ症状の最初の例。現行コードの経路とは別 |
| [Alacritty #7485](https://github.com/alacritty/alacritty/issues/7485) | クローズ（2023-12-28） | Hyprland #4287 と同じ原因で Alacritty が止まった | Hyprland 側の修正で解決。クライアントの変更なし | — | クライアント側で直さなかった先例 |
| [Hyprland #6417](https://github.com/hyprwm/Hyprland/issues/6417) | 解決（2024-06-12） | ワークスペースを別の出力へ移すと Kitty が止まる。移動後に再計算しなかった | [f687105](https://github.com/hyprwm/Hyprland/commit/f687105eff61aebff34669852e7153584286a357) 再計算の追加 | v0.41.1 | 「可視性を変える経路で再計算しない」型の先例 |
| [Hyprland #7191](https://github.com/hyprwm/Hyprland/issues/7191) | 解決（2024-08-18） | 非表示のワークスペースから表示中へ移した Kitty が止まる | [PR #7396](https://github.com/hyprwm/Hyprland/pull/7396)（[5afc4dc](https://github.com/hyprwm/Hyprland/commit/5afc4dc42e2409da62b7bcdf0ead90329e8d7a92)）移動時の再計算 | v0.43.0 | 0.57.2 の移動時の再計算はこの後継 |
| [Hyprland discussion #14224](https://github.com/hyprwm/Hyprland/discussions/14224) | クローズ（2026-04-30 起票） | ワークスペースに戻っても `suspended` が外れず、`activated` と同時に届く（単一モニターの #4287 型） | [PR #14227](https://github.com/hyprwm/Hyprland/pull/14227)（[450d8a0](https://github.com/hyprwm/Hyprland/commit/450d8a0bf703f3ec460d367f38d61b5966daf8fe)）状態送信の集約 | v0.55.0 | 今回と同じ同時送信が、修正を含む 0.57.2 で起きている。別の経路が残っている |
| [Hyprland discussion #15953](https://github.com/hyprwm/Hyprland/discussions/15953) | 未解決 | KVM でモニターを抜き差しすると一部のアプリが固まる | — | — | 同型の可能性があるが未確認 |
| [hyprwalk #2](https://github.com/Marcus-Arcadius/hyprwalk/issues/2) | 未解決 | ピン留めや強制描画のウィンドウが、描画されているのに `suspended` のまま固まる | — | — | 描画の判定と `suspended` の判定がずれる例 |
| [Resources #672](https://github.com/nokyan/resources/issues/672) | 回避（2026-05-09） | GTK4 アプリが `suspended` で更新を止め、Hyprland でグラフが止まる | [PR #679](https://github.com/nokyan/resources/pull/679) 更新停止を無効にする起動オプション | — | 省電力を捨てる回避で、Swiftify には採らない |
| [kitty 849dcd4](https://github.com/kovidgoyal/kitty/commit/849dcd424db630dcac345874d2bc3665f04276c1) | 仕様（2024-05-05） | `suspended` のウィンドウを描画しない省電力 | — | 0.35.0 | Kitty が影響を受ける理由 |
| [QTBUG-149232](https://qt-project.atlassian.net/browse/QTBUG-149232) | 修正済み | タイムアウト後のバッファの早期再利用で更新が止まる | [54c517d](https://github.com/qt/qtbase/commit/54c517de3263f505a905be39a92978f304edda84) | 6.12.1 に収録 | タイムアウトは 0 件のため該当しない |
| [Hyprland #16160](https://github.com/hyprwm/Hyprland/issues/16160) | 対応しない（クローズ） | 移動後に隣のタイルへ 200〜400 ms の残像 | — | — | 停止ではなく残像で、別の現象 |

## 原因候補と根拠

1. **Hyprland が表示中のウィンドウに `suspended` を残す（有力。経路は未特定）。** 根拠は、`activated` と `suspended` の同時送信、`suspended` の送信後もフレームコールバックが返ったこと、ワークスペースの切り替えでだけ解除されたこと、再計算が決まった時点でしか行われないこと、同型の不具合が過去に繰り返し修正されてきたこと。候補の経路は二つ。(a) モニターの現在のワークスペースが先に更新され、`changeWorkspace()` が早期に戻り、`setVisible(true)` だけが走る。(b) 移動後のフォーカスの復帰やポインターの移動で表示が変わるが、再計算が走らない。どちらも Hyprland のログで確かめる必要がある。
2. **Qt が矛盾した状態でも `suspended` に従い、自力で戻らない（確認済み）。** プロトコルの意味（通常は再描画されない）どおりの実装だが、`activated` や実際の描画と食い違う状態への備えがない。Kitty も同じ。
3. **停止が「崩れた表示」に見える仕組み（確認済み）。** 未露出の間も ack とビューポートの更新が続き、古いバッファが新しい寸法に伸縮される。
4. **除外したもの。** フレームコールバックのタイムアウト（QTBUG-149232 の型）はログで 0 件。Swiftify の `releaseResources()` と `d056168` のレイアウト修正は前回と今回で除外。GPU ドライバーや Mesa の描画失敗は、停止中に描画要求そのものが出ていないため当てはまらない。

## 修正方法・回避策の切り分け

| 区分 | 方法 | 評価 |
| --- | --- | --- |
| Hyprland（根本修正） | 表示中・フォーカス中・描画中のウィンドウに `suspended` を残さない。ワークスペースの可視性やモニターの現在のワークスペースを変える全経路と、フォーカスの変更の後に `updateSuspendedStates()` を一度だけ遅延実行する。送信は PR #14227 で一つの `configure` にまとまるため、負荷は小さい | 推奨。上流への報告には、Qt の状態出力と Hyprland のログをそろえた記録が必要 |
| Qt Wayland（堅牢化の提案） | `suspended` の間もフレームコールバックを一つだけ張り、`done` が返ったら次の `configure` まで露出として扱う。本当に隠れているなら `done` は返らず、追加の描画はない | 提案段階。今回は停止直前に `done` が返ったが、停止中も返り続けるかと、非表示のサーフェスに返さないかは未確認 |
| Qt Wayland（軽量案） | `activated` を `suspended` より優先する | 今回の停止のうち、フォーカスがない区間（38.793〜42.872 など）は救えない |
| Swiftify の製品コード | 根本修正はない。タイマーや定期的な更新は方針で除外し、Qt Quick は未露出の間の更新要求を描画しないため効果もない。hide と再表示による再マップ、`QQuickRenderControl` への置き換え、修正した QtWaylandClient の同梱（CachyOS はシステムの Qt を使う）、ネイティブインターフェースでのフレームコールバックの操作、`LD_PRELOAD` やプロキシで `xdg_wm_base` を v5 に制限する方法も採らない | 変更しない。必要になれば、`visible` かつ `active` で `exposed=false` が続く矛盾を診断ログに書く処理だけを検討する（未実装） |
| Qt の公開 API | 該当なし。`suspended` を無視する設定や、xdg-shell の版を制限する設定もない | — |
| 既存の環境変数・設定 | `QT_QPA_PLATFORM=xcb`（XWayland）は `suspended` を受けないため避けられるが、恒久策から除外する。`QT_WAYLAND_FRAME_CALLBACK_TIMEOUT`、`QSG_RENDER_LOOP=basic`、`QT_QUICK_BACKEND=software` は、どれも同じ expose の判定を通るため効果は見込めない（未実測）。Hyprland に `suspended` を止める設定はなく、`renderunfocused` は描画頻度にだけ関わる | 暫定の回避は、別のワークスペースへ切り替えて戻す操作 |

## 未確認事項

- 状態配列の中身を直接は読んでいない。`qt.qpa.wayland` を有効にすれば、Qt の出力で確認できる。
- Hyprland のどの経路で `suspended` が残るか。実際の移動操作（キーバインド、ディスパッチャー、追従の有無）。
- 移動のたびに起きるか、条件付きか。22:13 の試行では、直前の移動は 0.39 秒で復帰した。
- Hyprland の 0.57.2 より新しい版で直っているか。
- Firefox が実際に v6 で結合しているか、止まらない理由がどの経路か。
- ChatGPT デスクトップの導入形態（Electron の版、Wayland か XWayland か）。
- Hyprland が、表示中で `suspended` のサーフェスにフレームコールバックを返し続けるか。非表示のサーフェスには返さないか。Qt の堅牢化案の前提になる。
- Kitty の停止を、この端末のログで確認していない。
- 22:11 の試行の停止が `suspended` によるものか。

## 最小限の実機検証

GUI の操作はユーザーが行う。停止を繰り返し再現させる必要はなく、通常の移動で一度起きたときの記録で足りる。Hyprland のログは Lua 設定の `hyprctl eval` で一時的に有効にし、終わったら元に戻す。

```bash
run=$(mktemp -d)
hyprctl version >"$run/hyprland-version.txt"
pacman -Q qt6-base qt6-wayland hyprland >"$run/packages.txt"
hyprctl getoption debug:disable_logs >"$run/disable-logs-before.txt"
hyprctl eval 'hl.config({ debug = { disable_logs = false } })'
```

```bash
QT_LOGGING_RULES='qt.qpa.wayland.debug=true;qt.qpa.wayland.backingstore.debug=true;swiftify.render.trace.info=true' \
  bash tools/wayland-render-probe/launch.sh "$run/current" \
    /absolute/path/to/integration/swiftify --local-only
```

1. いつもの方法で Swiftify を別のワークスペースへ移す。直前と直後の時刻を別の端末で `date +%s%3N` で記録し、使ったキーバインドを控える。
2. 表示が崩れたら 3 秒ほど待ち、`hyprctl -j activeworkspace` と `hyprctl -j clients` の出力を保存する。その後、別のワークスペースへ切り替えて戻す。
3. Swiftify を終了してから Hyprland のログを複製し、設定を戻す。

```bash
cp "$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/hyprland.log" "$run/"
hyprctl eval 'hl.config({ debug = { disable_logs = true } })'
rg 'suspended|xdg_toplevel#[0-9]+\.configure|frame callback|swiftify\.render\.trace: (expose|activate|deactivate)' \
  "$run/current/client.log"
```

- Qt の出力で `activated` を含み `suspended true` の状態が続けば、Hyprland の再計算漏れと確定する。Hyprland のログで直前のフォーカスとワークスペースのイベントを確認し、上流への報告にまとめる。
- `suspended false` なのに `exposed=false` が続けば、Qt 側の別の経路を疑う。タイムアウトの記録の有無を確認する。
- 余裕があれば、追従する移動と `movetoworkspacesilent` の後に切り替える移動を比べる。Kitty を `WAYLAND_DEBUG=1` で起動して同じ移動を行い、状態配列の並びを比べる。
- ログを共有する場合は、ローカル環境と入出力に由来する識別情報を確認する。
