# Hyprland のワークスペース移動後に描画が止まる場合の診断

## 実機で確認されている症状

CachyOS の Hyprland で Swiftify 自体を別ワークスペースへ移すと、ウィンドウサイズが同じ場合にも表示異常が続く。表示の背後にあるボタンは反応し、別のワークスペースに切り替えて戻ると表示は復旧する。手動リサイズと隣のウィンドウ追加によるリサイズでは発生していない。同一ワークスペース内の位置移動は比較試験に含める。

2026-12-04 の報告では、同じ移動で Kitty にも同様の停止が起きる。ChatGPT のデスクトップアプリ、Mission Center、Firefox では起きない。[アプリ別の実装比較](#アプリ別の実装比較)のとおり、ネイティブ Wayland のクライアントが Hyprland から受け取る状態は同じで、受け取った後の反応が異なる。

同日の追加報告で、ショートカットキーでの移動では起きず、Super キーとマウスでウィンドウを掴んだままスクロールでワークスペースを切り替えたときに起きると分かった。Hyprland のドラッグ経路で `suspended` が再計算されない箇所をソースで特定し、修正差分と回帰テストを用意した（[ドラッグ経路での再計算漏れ](#hyprland-のドラッグ経路での再計算漏れ)）。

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

対象は 2026-12-03 の 22:11 と 22:13（JST）に `launch.sh` で取得したローカルのログ。リポジトリには含めない。環境は CachyOS、Hyprland 0.57.2（Lua 設定）、システムの Qt 6.12.1。22:13 の試行では、`WAYLAND_DEBUG=client`、`qt.qpa.wayland.backingstore`、Swiftify の描画トレースを同時に記録した。Hyprland は `xdg_wm_base` v7 を広告し、Qt は v6 で結合した。どちらもネイティブ Wayland の接続。状態配列の中身は直接読んでいない。以下で `suspended` や `activated` と書く箇所は、配列の長さ、Qt の反応、タイムアウトの記録がないことからの推定で、確度は[確度の区別](#確度の区別)に分けて記す。 [Hyprland の広告版](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/managers/ProtocolManager.cpp#L202) · [Qt の結合版](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshellintegration.cpp#L18)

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
- 停止直前の最後のフレーム（952×1149 のバッファ）は、`suspended` を含む `configure` を受けた後に描かれた。そのフレームコールバックは 6 ms 後（13:13:29.964）に返った。Hyprland のソースでは、コールバックは描画したときか、モニターの現在のワークスペースにあるときに返る。`suspended` を送った直後も、このウィンドウは表示中のワークスペースにあったと考えられる（推定）。
- 停止中の 20 回の `ack_configure` ごとに、Qt は `wp_viewport.set_destination` と `commit` だけを送った。`attach` と `frame` は 0 回。指定先は 945×1145〜1904×1149 の間で変わり、最後のバッファが拡大・縮小されて表示される。持続的な「崩れた表示」はこれで説明できる。未露出のウィンドウでも ack をコミットする処理は Qt の `602fa3f` に由来し、6.12.1 の `applyConfigure()` にある。 [Qt 602fa3f](https://github.com/qt/qtbase/commit/602fa3f3370690f6d197dfe37e57aa3648ea751b) · [applyConfigure](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L724-L746)
- `qt.qpa.wayland.backingstore` は有効だったが、タイムアウトを示す `Didn't receive frame callback in time` は 0 件だった。停止はフレームコールバックのタイムアウト（QTBUG-149232 の経路）ではない。残る経路は `suspended` による expose の判定だけで、これは消去法による推定。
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
| Mission Center | 1.2.0。GTK4 4.24.2 | v7 | `GtkWindow:suspended` プロパティを更新するだけ。アプリはこのプロパティを使っていない | 止まらない | 発生しない（報告）。`GDK_DEBUG=events` で `focused` と `suspended` の同時通知が続くことを実機で確認 |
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

1. **Hyprland が表示中のウィンドウに `suspended` を残す（有力。ドラッグ経路の再計算漏れをソースで特定。[詳細](#hyprland-のドラッグ経路での再計算漏れ)）。** 根拠は、`activated` と `suspended` の同時送信（配列の長さからの推定）、`suspended` の送信後もフレームコールバックが返ったこと、ワークスペースの切り替えでだけ解除されたこと、再計算が決まった時点でしか行われないこと、同型の不具合が過去に繰り返し修正されてきたこと。候補の経路は二つ。(a) モニターの現在のワークスペースが先に更新され、`changeWorkspace()` が早期に戻り、`setVisible(true)` だけが走る。(b) 移動後のフォーカスの復帰やポインターの移動で表示が変わるが、再計算が走らない。どちらも Hyprland のログで確かめる必要がある。その後、操作による違いの報告から、ドラッグ中にワークスペースを切り替え、次のポインター移動で所属が変わる経路と特定した。(b) のうち、ポインターの移動で所属が変わる形にあたる。
2. **Qt が矛盾した状態でも `suspended` に従い、自力で戻らない（Qt の挙動はソースで確認。今回 Qt が `suspended` を受けたことは推定）。** プロトコルの意味（通常は再描画されない）どおりの実装だが、`activated` や実際の描画と食い違う状態への備えがない。Kitty も同じ。
3. **停止が「崩れた表示」に見える仕組み（ログで確認）。** 未露出の間も ack とビューポートの更新が続き、古いバッファが新しい寸法に伸縮される。
4. **除外したもの。** フレームコールバックのタイムアウト（QTBUG-149232 の型）はログで 0 件。Swiftify の `releaseResources()` と `d056168` のレイアウト修正は前回と今回で除外。GPU ドライバーや Mesa の描画失敗は、停止中に描画要求そのものが出ていないため当てはまらない。

## 修正方法・回避策の切り分け

| 区分 | 方法 | 評価 |
| --- | --- | --- |
| Hyprland（根本修正） | 表示中・フォーカス中・描画中のウィンドウに `suspended` を残さない。ワークスペースの可視性やモニターの現在のワークスペースを変える全経路と、フォーカスの変更の後に `updateSuspendedStates()` を一度だけ遅延実行する。送信は PR #14227 で一つの `configure` にまとまるため、負荷は小さい | 推奨。ドラッグ経路については、`CWindow::moveToWorkspace()` で再計算する 1 行の差分と回帰テストを用意した（[詳細](#hyprland-のドラッグ経路での再計算漏れ)）。上流への投稿は未実施 |
| Qt Wayland（堅牢化の提案） | `suspended` の間もフレームコールバックを一つだけ張り、`done` が返ったら次の `configure` まで露出として扱う。本当に隠れているなら `done` は返らず、追加の描画はない | 提案段階。今回は停止直前に `done` が返ったが、停止中も返り続けるかと、非表示のサーフェスに返さないかは未確認 |
| Qt Wayland（軽量案） | `activated` を `suspended` より優先する | 今回の停止のうち、フォーカスがない区間（38.793〜42.872 など）は救えない |
| Swiftify の製品コード | タイマーや定期的な更新は方針で除外し、Qt Quick は未露出の間の更新要求を描画しないため効果もない。アプリ側の回避策は[Swiftify 側の回避策の候補](#swiftify-側の回避策の候補)で再検討した | 既定で無効の試作を作り、専用ブランチに保存して中断した（`integration` には含めない）。採否は上流の状況を見て判断する |
| Qt の公開 API | 該当なし。`suspended` を無視する設定や、xdg-shell の版を制限する設定もない（[追加調査](#qt-の環境変数公開-api設定6121)） | — |
| 既存の環境変数・設定 | `QT_QPA_PLATFORM=xcb`（XWayland）は `suspended` を受けないため避けられるが、恒久策から除外する。`QT_WAYLAND_FRAME_CALLBACK_TIMEOUT`、`QSG_RENDER_LOOP=basic`、`QT_QUICK_BACKEND=software` は、どれも同じ expose の判定を通るため効果は見込めない（未実測）。Hyprland に `suspended` を止める設定はなく、`renderunfocused` は描画頻度にだけ関わる | 暫定の回避は、別のワークスペースへ切り替えて戻す操作 |

## 未確認事項

- Swiftify（Qt）が受けた状態配列の中身は直接読んでいない。`qt.qpa.wayland` を有効にすれば、Qt の出力で確認できる。Hyprland が `activated` と `suspended` を同時に送ることは、Mission Center（GTK4）を `GDK_DEBUG=events` で起動すると、`focused`（xdg の `activated`）と `suspended` が同時に通知され続けた（ユーザーが実機で確認）。
- 実機の停止が、ソースで特定したドラッグ経路によるものか。ログのポインター座標はドラッグを示すが、Swiftify の状態配列は読んでいない。修正は上流に任せ、修正版の Hyprland と hyprtester は動かさない（[詳細](#hyprland-のドラッグ経路での再計算漏れ)）。
- 移動のたびに起きるか、条件付きか。22:13 の試行では、直前の移動は 0.39 秒で復帰した。
- Hyprland の 0.57.2 より新しい版で直っているか。2026-12-04 の main のソースでは再計算の箇所に変化がない（[追加調査](#hyprland-main-の状況)）。実機では試していない。
- Firefox が実際に v6 で結合しているか、止まらない理由がどの経路か。
- ChatGPT デスクトップの導入形態（Electron の版、Wayland か XWayland か）。
- Hyprland が、表示中で `suspended` のサーフェスにフレームコールバックを返し続けるか。非表示のサーフェスには返さないか。ソースからの条件は[追加調査](#suspended-中にフレームコールバックが返る条件)に記した。停止中の実測はない。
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

## 追加調査（2026-12-04）

Swiftify 側の回避策、Qt と他の実装の復旧方法、Hyprland の未対応の経路を、根本修正と並行して調べた。製品コードは変更していない。

### 確度の区別

Swiftify（Qt）の状態配列の中身を直接読むまでは、次のとおり区別する。GTK4 で確かめた状態は確定とした。

| 区分 | 内容 | 根拠 |
| --- | --- | --- |
| 確定 | 停止中の 16.05 秒、Qt は `visible=true` のまま `exposed=false` で、`frame` と `attach` を送らなかった | Wayland と描画トレースのログ |
| 確定 | 停止中にフレームコールバックのタイムアウトは起きていない | `qt.qpa.wayland.backingstore` を有効にした記録で該当 0 件 |
| 確定 | Qt 6.12.1 で、表示済み・設定済みのトップレベルが `exposed=false` になる経路は、`suspended` とタイムアウトの二つだけ | [calculateExposure](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L1605-L1620) · [isExposed](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshell.cpp#L424-L437) |
| 確定 | 停止直前、`suspended` を含むとみられる `configure` の後に描いたフレームのコールバックは 6 ms 後に返った | Wayland のログ |
| 推定（消去法） | 停止中の `configure` に `suspended` が含まれていた | 上の三つと配列の長さ |
| 確定 | Hyprland がフォーカスを持つウィンドウに `activated` と `suspended` を同時に送り続けることがある | Mission Center（GTK4）の `GDK_DEBUG=events` で `focused` と `suspended` の同時通知が続いた（ユーザーの実機確認） |
| 推定（GTK4 の確認で補強） | Swiftify にも `activated` と `suspended` が同時に届いていた | `array[28]` の長さと `active=true`。同じ組み合わせが GTK4 で確認されている |
| 推定（ソースで特定） | ドラッグ中の切り替えの後、次のポインター移動で所属が変わり、再計算されずに `suspended` が残った | [ドラッグ経路](#hyprland-のドラッグ経路での再計算漏れ)。実機での確認は未実施 |

### Qt の環境変数・公開 API・設定（6.12.1）

いずれも `suspended` による停止を避けられない。

| 手段 | 結果 | 根拠 |
| --- | --- | --- |
| `QT_WAYLAND_FRAME_CALLBACK_TIMEOUT` | タイムアウトの時間だけを変える。`suspended` の判定は別の条件 | [calculateExposure](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L1605-L1620) |
| `QT_WAYLAND_DISABLED_INTERFACES` | インターフェース名でしか無効にできず、版は制限できない。`xdg_wm_base` を無効にすると xdg-shell 自体が使えず、Hyprland では窓を出せない | [qwaylanddisplay.cpp](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylanddisplay.cpp#L674-L677) |
| `QT_WAYLAND_SHELL_INTEGRATION` | シェル統合のプラグインを選ぶ。同梱は xdg-shell、wl-shell、ivi-shell、qt-shell、fullscreen-shell-v1 で、Hyprland で使えるのは xdg-shell だけ。`QT_PLUGIN_PATH` の独自プラグインも選べる（下の候補 C） | [qwaylandintegration.cpp](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandintegration.cpp#L433-L451) |
| `QSG_RENDER_LOOP=basic` | `isRenderable()` が露出を要求する | [isRenderable](https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/items/qquickwindow.cpp#L2088-L2092) · [basic の露出処理](https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/scenegraph/qsgrenderloop.cpp#L784-L799) |
| `QT_QUICK_BACKEND=software` | 描画前に `isExposed()` を確かめる | [software の描画](https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/scenegraph/adaptations/software/qsgsoftwarerenderloop.cpp#L198) |
| `QWindow::requestUpdate()`、`QQuickWindow::update()` | どの描画ループも未露出のウィンドウを描かない | 上の各ループ |
| expose イベントの注入（非公開の QPA） | イベントの露出値はプラットフォームウィンドウの `isExposed()` から取られるため、注入しても未露出のまま | [ExposeEvent](https://github.com/qt/qtbase/blob/v6.12.1/src/gui/kernel/qwindowsysteminterface.cpp#L315-L320) |
| ネイティブリソース（`surface`、`xdg_toplevel`） | 要求は送れるが、Qt が登録したイベント処理は差し替えられない。libwayland は登録済みのリスナーの再設定を拒否する | [xdg_toplevel の取得](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/plugins/shellintegration/xdg-shell/qwaylandxdgshell.cpp#L510-L512) · [wl_proxy_add_listener](https://gitlab.freedesktop.org/wayland/wayland/-/blob/1.26.0/src/wayland-client.c#L655-L667) |

### Qt Quick 以外の Qt アプリ

- Qt Widgets の shm バックストアは、未露出の間も再描画するが `safeCommit()` がコミットしない。画面は同じように止まり、露出が戻ると反映される。 [safeCommit](https://github.com/qt/qtbase/blob/v6.12.1/src/plugins/platforms/wayland/qwaylandwindow.cpp#L793-L800)
- Qt アプリに固有の Hyprland での報告と、Qt 側の解決事例は見つからなかった。[QTBUG-109775](https://qt-project.atlassian.net/browse/QTBUG-109775)（Qt 6.4 の WebEngine が sway で止まる）は Mesa 22.3.5 で直った別の原因。

### 他の実装から応用できる復旧方法

| 実装 | 方法 | 応用 |
| --- | --- | --- |
| GTK4 | 描画の間引きはフレームコールバックだけで行い、待っている間は更新を凍結する。`suspended` はプロパティとして公開するだけ | Qt が `suspended` を使わなければ、同じくフレームコールバックで止まり、再開する |
| Firefox | フレームコールバックが一定時間（`layout.throttled_frame_rate` から決まる間隔）来なければ隠れたと判断し、届けば `VISIBLE` に戻す | フレームコールバックの到着を、表示されている根拠として扱う |
| Chromium | 既定の経路では `suspended` で止めない。外部 BeginFrame（既定で無効）は `suspended` で止まり、復旧タイマーも止める | `suspended` 単独では描画を止めない |
| Resources | 起動オプションで、`suspended` による更新停止を無効にする | 省電力を失うため採らない |

[GTK4 のフレーム処理](https://gitlab.gnome.org/GNOME/gtk/-/blob/4.24.2/gdk/wayland/gdksurface-wayland.c#L270-L290) · [GTK4 の凍結](https://gitlab.gnome.org/GNOME/gtk/-/blob/4.24.2/gdk/wayland/gdksurface-wayland.c#L445-L465) · [Firefox の判定](https://github.com/mozilla-firefox/firefox/blob/FIREFOX_161_0_1_RELEASE/widget/gtk/WaylandVsyncSource.cpp#L211-L289) · [Chromium の復旧タイマー](https://github.com/chromium/chromium/blob/158.0.8127.89/ui/ozone/platform/wayland/host/begin_frame_source_wayland.cc#L265-L284)

Firefox が今回止まらない理由は、この判定によるという説明が最も有力（推定）。

### Hyprland の過去の修正が対応していない経路

過去の修正が扱った経路は次のとおり。

| 修正 | 版 | 対応した経路 |
| --- | --- | --- |
| [f9c13b6](https://github.com/hyprwm/Hyprland/commit/f9c13b614c780c45933440ddecaaa57cc5f1cc12) | v0.34.0 | 判定を描画の条件からワークスペースの可視性に変えた（discussion #14224 の説明による） |
| [f687105](https://github.com/hyprwm/Hyprland/commit/f687105eff61aebff34669852e7153584286a357) | v0.41.1 | ワークスペースを別のモニターへ移したとき |
| [5afc4dc](https://github.com/hyprwm/Hyprland/commit/5afc4dc42e2409da62b7bcdf0ead90329e8d7a92) | v0.43.0 | `moveWindowToWorkspace()` でウィンドウを移したとき |
| [450d8a0](https://github.com/hyprwm/Hyprland/commit/450d8a0bf703f3ec460d367f38d61b5966daf8fe) | v0.55.0 | 状態の送信をまとめ、途中の状態を送らない。再計算の箇所は増やしていない |

0.57.2 と main のソースで、次の経路は再計算しない。

1. **フォーカスの変更。** `rawWindowFocus()` は `suspended` を見直さない。今回の停止中にフォーカスの出入りが 3 回あったが、解除されなかった（ログ）。 [FocusState](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/FocusState.cpp#L98)
2. **レイアウト経由の移動。** 方向キーでのモニター間の移動、ドラッグ、グループ操作、ピン留めの解除は、`assignToSpace()` から `CWindow::moveToWorkspace()` を直接呼ぶ。discussion #15953 の報告者は、`Super+Shift+矢印` での移動では解除されず、`Super+Shift+数字` では解除されたと書いている。 [assignToSpace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/target/WindowTarget.cpp#L260-L280) · [dwindle の移動](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/algorithm/tiled/dwindle/DwindleAlgorithm.cpp#L592-L597)
3. **モニターの再接続。** 0.56.2 の `setupDefaultWS()` は、ワークスペースを表示にした後で再計算しない。続く `changeWorkspace()` は早期に戻る。報告者のパッチ（再計算を 1 行足す）で 2 回とも直ったと報告されている。main ではこの処理が書き換えられた。 [discussion #15953](https://github.com/hyprwm/Hyprland/discussions/15953)
4. **`activateWorkspace()`。** `changeWorkspace()` の後で `setVisible(true)` を設定する。`changeWorkspace()` が早期に戻った場合は、3 と同じ形になる（静的な推定）。
5. **描画の条件とのずれ。** ワークスペースのアニメーション中、スワイプのプレビュー、ピン留め、移動のアニメーションでは描画するが、`suspended` の判定はこれらを見ない。いずれも一時的。 [描画の判定](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/Renderer.cpp#L234-L262)

今回は単一モニターのため 2〜4 は当てはまりにくい。ログでは、ポインターが約 30 ms 後にウィンドウ中央（476, 574）へ入り直している。当初は追従する移動の最後の `warpCursor()` と考えた。その後、停止はドラッグ中のスクロールでの切り替えで起きると分かり、2 のドラッグの経路と特定した。座標を見直すと、入り直す前から `motion` が届き続け、ウィンドウ内の座標は中央から動いていなかった。ウィンドウがポインターと一緒に動くドラッグの記録と合う（推定。[詳細](#hyprland-のドラッグ経路での再計算漏れ)）。

### Hyprland main の状況

2026-12-04 時点の main（[c67d43f](https://github.com/hyprwm/Hyprland/tree/c67d43fcccce7b6dfdbbcf8b2c9e5826ef3c6a43)）では、`updateSuspendedStates()` の呼び出し箇所と `suspended` の送信処理は 0.57.2 と同じで、行番号だけが違う。v0.57.2 に含まれない main の 392 コミットには、ジオメトリのトランザクションなどの変更があるが、`suspended` の再計算は増えていない。discussion #15953 は未解決で、対応する PR は見つからなかった。main で直っている根拠はない（ソースのみ。実機では試していない）。

### suspended 中にフレームコールバックが返る条件

Hyprland 0.57.2 は、`suspended` の有無ではなく、描画とワークスペースの可視性でフレームコールバックを返す。

- ウィンドウを描画したとき（提示時に返す）。描画するのは、ワークスペースが表示中、ピン留め、ワークスペースのアニメーション中、スワイプのプレビュー中、移動のアニメーション中のいずれか。 [提示時の処理](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/pass/SurfacePassElement.cpp#L184) · [frame の送信](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/core/Compositor.cpp#L413-L422)
- 損傷のない描画や、描画を予定していない提示の後には、モニターの現在のワークスペースと特殊ワークスペースのビュー全てに返す。 [損傷がない場合](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/Renderer.cpp#L2451-L2456) · [提示後](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp#L199-L210)
- コールバックを待つコミットは、ウィンドウのワークスペースが表示中のときだけ次の描画を予定させる。 [コミット時](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/Window.cpp#L1788-L1805) · [描画の予定](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/Renderer.cpp#L2998-L3007)
- `render_unfocused` のウィンドウは、描画されていなければ `misc:render_unfocused_fps`（既定 15）の間隔で受け取る。 [render_unfocused](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/render/Renderer.cpp#L188-L205)

このため、表示中のワークスペースにあるのに `suspended` が付いた状態では、フレームの要求に次の描画で `done` が返る（ソースからの推定）。今回のログの 6 ms と、discussion #15953 の報告（ghostty は `suspended` のまま要求した全てのコールバックを受け取った）がこれと合う。本当に隠れている場合は、上の例外を除いて返らない。Smithay を使う COSMIC と niri は、隠れたウィンドウにも約 1 秒ごとに返していたと報告されている（[Smithay #2138](https://github.com/Smithay/smithay/issues/2138)、2026-08 にクローズ）。

### Qt 側の低負荷な復旧案と副作用

上流の Qt への提案候補。

| 案 | 内容 | 負荷 | 副作用 |
| --- | --- | --- | --- |
| Q1 フレームコールバックで確かめる | `suspended` の間も ack のコミットに `frame` を一つ付け、`done` が返れば次の `configure` まで露出として扱う | 本当に隠れていれば `done` は来ず、追加の描画はない | 隠れた窓にも返すコンポジターでは、その間隔で描く |
| Q2 `activated` を優先 | `activated` があれば `suspended` を無視する | なし | フォーカスのない表示中の区間（今回の 38.793〜42.872 など）は救えない。ほかのコンポジターでの正当な組み合わせの有無は未確認で、その場合もタイムアウトの 100 ms で止まる |
| Q3 `suspended` を使わない | Qt 6.6 以前の動きに戻し、タイムアウトだけで止める | 隠れた直後に最大で 1 フレームと 100 ms | 隠れた窓にも返すコンポジターでは描き続ける |

Q1 が最も精確で、提案の第一候補。

### Swiftify 側の回避策の候補

最有力は A。既定で無効の試作を作り、上流での修正を優先して中断した。試作は専用ブランチにある（[試作の状況](#swiftify-側の試作中断中)）。

**A. `xdg_toplevel.configure` の状態配列から `suspended` を除く（プロセス内のシンボル差し替え）**

- 仕組み: Swiftify の実行ファイルが `wl_proxy_add_listener` を定義して公開すると、Qt の xdg-shell プラグインからの呼び出しはそちらに解決される。この端末の `libxdg-shell.so`（qt6-base 6.12.1）は、この関数を未定義シンボルとして参照している（確認済み）。`xdg_toplevel` のリスナーだけを包み、`configure` の配列から `suspended` を除いて Qt に渡す。ほかのイベントとオブジェクトは、そのまま本来の関数に渡す。
- 効果（推定）: Qt は `suspended` を受け取らず、Qt 6.6 以前や Sway と同じく、フレームコールバックで止まって再開する。矛盾した状態では Hyprland がフレームコールバックを返すため、描画が続く。本当に隠れた場合はコールバックが来ず、100 ms のタイムアウトで未露出になる。表示に戻ると、残っていたコールバックの `done` で再開する。クラウドの Sway 試験で観測した経路と同じ。
- 負荷: 隠れた直後に最大で 1 フレームと 100 ms のタイマー。常時の再描画やアプリ側のタイマーはない。非表示時の描画停止は、フレームコールバックの経路で保たれる。
- 範囲: Hyprland（`HYPRLAND_INSTANCE_SIGNATURE` がある場合）に限り、環境変数で無効にできるようにする。隠れた窓にもフレームコールバックを返すコンポジターでは使わない。
- 依存: libwayland の安定した ABI と xdg-shell のイベントの形だけ。Qt の非公開 API や版には依存しない。Qt がリスナーの登録方法を変えた場合は、差し替えが効かなくなり、今と同じ動作に戻る。
- 危険: シンボルの差し替えは一般的な手法ではなく、レビューと保守の負担がある。リンク時にシンボルの公開（`--export-dynamic-symbol`）が要る。同じプロセスで xdg_toplevel を作るほかのライブラリにも効く。Qt 6.12.1 より前はタイムアウト経路に QTBUG-149232 の不具合がある。
- 判定: 製品コードと前提を変える変更のため、承認を得てから試作し、Hyprland の実機で確かめる。

**ほかの候補**

| 候補 | 内容 | 評価 |
| --- | --- | --- |
| B 矛盾を検出して作り直す | `WindowActivate` やポインター入力を受けたのに `isExposed()` が false のとき、`hide()` と `show()` で新しいトップレベルを作る。Qt 6.12.1 は hide でシェルの役割を破棄する | 公開 API だけで、イベント駆動。Hyprland では新しいウィンドウとして配置し直され、タイルの位置、開くアニメーション、フォーカスが変わる。手動の復旧操作としてなら検討できる |
| C 独自のシェル統合プラグイン | xdg-shell プラグインを複製して `isExposed()` を直し、`QT_WAYLAND_SHELL_INTEGRATION` で選ぶ | Qt の判定を直接直せるが、Qt の非公開 API に依存し、Qt の更新ごとに再ビルドと追従が要る。CachyOS のシステム Qt の更新で壊れる |
| D `QQuickRenderControl` | 露出に関係なく自前で描画して提示する | 公開 API だが、UI 全体の描画経路を作り直す規模。隠れた時の停止も自前で作る必要がある |
| E Hyprland の IPC | 特殊ワークスペースの切り替えなどで再計算を起こす | 画面がちらつく。同じモニターへのワークスペース移動などの無害な操作は早期に戻るため、目に見えない再計算の起こし方はない |
| F XWayland で起動 | `suspended` を受けない | 恒久策から除外 |

### 追加の実機確認

上の「最小限の実機検証」に次を加える。どれも GUI の操作はユーザーが行う。

- GTK4 のアプリ（Mission Center など）を `GDK_DEBUG=events` で起動し、同じ移動を行う。GTK4 は `configure` の状態を名前で出し（`suspended` を含む）、フレームコールバックごとに `frame` を出す。状態配列の中身と、`suspended` の間もフレームコールバックが返るかを、Swiftify を使わずに直接確かめられる。discussion #14224 では Arch の配布版でこの出力を得ている。 [GTK4 の出力](https://gitlab.gnome.org/GNOME/gtk/-/blob/4.24.2/gdk/wayland/gdktoplevel-wayland.c#L695-L702)
  - 実施済み: ユーザーが Mission Center で、`focused` と `suspended` の同時通知が続くことを確認した。`suspended` の間にフレームコールバックが返るかは報告されていない。
- 候補 A を試作する場合は、同じ移動の前後で、Qt のログに `Didn't receive frame callback in time` と、その後の再開が出ることを確かめる。隠れている間の CPU と GPU の使用率を、候補 A の有無で比べる。

## Hyprland のドラッグ経路での再計算漏れ

2026-12-04 の実機の報告で、操作による違いが分かった。ショートカットキーで別のワークスペースへ移すと正常に表示される。Super キーとマウスでウィンドウを掴んだまま、スクロールに割り当てたワークスペースの切り替えで移すと、描画が止まる。この違いを手がかりに、Hyprland のソースで原因箇所を特定し、修正差分と回帰テストを用意した。Hyprland の修正は上流のメンテナーに任せる方針で、報告はユーザーが行う。報告に要る事実は[報告資料](upstream/hyprland-drag-suspended-report.md)にまとめ、差分は[参考資料](upstream/hyprland-drag-suspended.patch)として保存した。修正版はシステムに導入しておらず、hyprtester も Hyprland のビルドも行わない。

### ドラッグ中の処理の順序

v0.57.2 と main（c67d43f）のソースで確認した。どちらも順序は同じ。

| 段階 | 処理 | `suspended` |
| --- | --- | --- |
| 1. ドラッグ開始 | `dragBegin()` | 再計算しない |
| 2. スクロールで切り替え | スクロールのバインドを処理する `onAxisEvent()` は、ドラッグを終えない。キーとボタンの処理は、先に `endDragTarget()` でドラッグを終える。`Actions::changeWorkspace()` が `CMonitor::changeWorkspace(ws, false, true)` を呼ぶ。この関数は旧ワークスペースを非表示に、新しいワークスペースを表示にして、最後に `updateSuspendedStates()` を呼ぶ。掴んでいるウィンドウはまだ旧ワークスペースに属するため、ここで `suspended` が付く。第 3 引数が `true` なので、関数の中でポインターの移動は模擬されない | 付く（この時点では正しい） |
| 3. 次のポインター移動 | `CDragStateController::mouseMove()` が `assignToSpace(WS->space())` を呼ぶ。`CWindowTarget::assignToSpace()` を経て `CWindow::moveToWorkspace()` に至り、ウィンドウは表示中のワークスペースに移る。ここで再計算されない | 残る |
| 4. ドラッグ終了 | `dragEnd()` | 再計算しない |

ショートカットでの移動は、`Actions::moveToWorkspace()` から `CGlobalWindowController::moveWindowToWorkspace()` を呼ぶ。この関数は `moveToWorkspace()` で移した後に `updateSuspendedStates()` を呼ぶため、正常に表示される。ドラッグの経路では、別のワークスペースへ切り替えて戻すなどで次に再計算が走るまで、`suspended` が残る。

実機のログでは、`configure` が約 30 ms の間隔で 2 回届いた（`array[24]` の後に `array[28]`）。この間隔は、2 のスクロールと 3 のポインター移動が別々の入力イベントとして処理されたことと合う。この試行では操作の種類を控えていなかったが、13:13:29.815 から 30.423 まで、`motion` が約 7.5 ms ごとに届く間、ウィンドウ内の座標は 952×1149 のウィンドウのほぼ中央（476, 574）から動かなかった。ウィンドウがポインターと一緒に動いていたことになり、ドラッグの記録と合う。30.513 にタイルの寸法（1900×1145）の `configure` が届いた後は、座標が動き出す（ボタンを離した）。状態配列の中身は読んでいないため、どれも推定にとどまる。

[changeWorkspace（v0.57.2）](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp#L1330-L1422) · [main](https://github.com/hyprwm/Hyprland/blob/c67d43fcccce7b6dfdbbcf8b2c9e5826ef3c6a43/src/output/Monitor.cpp#L1344-L1436) · [Actions::changeWorkspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L1027-L1056) · [キーとボタンでのドラッグ終了](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/keybinds/Manager.cpp#L223) · [onAxisEvent](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/keybinds/Manager.cpp#L312-L346) · [mouseMove の assignToSpace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/supplementary/DragController.cpp#L490) · [main](https://github.com/hyprwm/Hyprland/blob/c67d43fcccce7b6dfdbbcf8b2c9e5826ef3c6a43/src/layout/supplementary/DragController.cpp#L508) · [CWindowTarget::assignToSpace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/target/WindowTarget.cpp#L260-L273) · [CWindow::moveToWorkspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/Window.cpp#L450-L491) · [moveWindowToWorkspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L38-L88) · [Actions::moveToWorkspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L383-L420)

### discussion #15995 との関係

- [discussion #15995](https://github.com/hyprwm/Hyprland/discussions/15995)（2026-08-25 起票、クローズ）は、同じ操作（ボタンを押したままのワークスペース切り替え）で起きる別の不具合の報告。`changeWorkspace()` の `releaseAllMouseButtons()` が押下中のボタンの記録を消し、マウスの解放バインドが落ちる。同じ内容の Issue #15994 はクローズされ、続く [discussion #15996](https://github.com/hyprwm/Hyprland/discussions/15996) が未解決で残っている。
- #15995 の本文は末尾で別件にも触れている。同じ操作で落としたウィンドウに `suspended` が残り、プロトコルに従うクライアントが止まるという内容で、今回の 3 と同じ観察。ただし、その別件の報告は 2026-12-04 時点で公開されていない（見つからない）。
- `suspended` の件は 3 の再計算漏れで、解放バインドの件とは独立している。#15995 の修正案（押下中のボタンの記録を消さない）では直らない。
- #15995 には、テンプレートを使わず LLM が書いた投稿だとして、本人の言葉での書き直しを求めるコメントが付いた。上流へ出す場合は、Discussion のテンプレートに沿い、本人の言葉で書く必要がある。

### 修正案の比較

| 案 | 変更 | 対象 | 評価 |
| --- | --- | --- | --- |
| B（推奨） | `CWindow::moveToWorkspace()` で、所属を変えた後に `updateSuspendedStates()` を呼ぶ | ドラッグに加え、同じ形の経路全て。ドラッグしたウィンドウをグループに落とす場合（グループの処理が `moveToWorkspace()` を直接呼ぶ）、レイアウト経由の移動、`onUpdateSpace()`、スワロー、ピン留めの移動 | 1 行。所属が実際に変わったときだけ走る |
| A | `CDragStateController::mouseMove()` で `assignToSpace()` の前後のワークスペースを比べ、変わったら再計算する | ドラッグだけ | 変更は最小だが、同じ形の他の経路が残る。切り替え後に動かさずにグループへ落とす場合も直らない |
| C | ウィンドウ単位の `CWindow::updateSuspended()` を足し、`updateSuspendedStates()` もそれを使う | B と同じ | 1 ウィンドウ分の計算で済むが、関数が増える。B の負荷が問題になった場合の代案 |
| 採らない | `changeWorkspace()` で、掴んでいるウィンドウを先に新しいワークスペースへ移す | — | ドラッグで所属を変える時点が変わり、挙動の変更が大きい |

B の差分（main c67d43f に対して作成）:

```diff
--- a/src/desktop/view/window/Window.cpp
+++ b/src/desktop/view/window/Window.cpp
@@ -482,6 +482,11 @@ void CWindow::moveToWorkspace(PHLWORKSPACE pWorkspace) {
 
     m_swallowing->moveToWorkspace(pWorkspace);
 
+    // moving between a hidden and a visible workspace changes whether the window is suspended. Not every
+    // caller recomputes it afterwards: an interactive drag reassigns the window on the next motion after
+    // the view has already switched workspaces, which would otherwise leave it suspended while shown.
+    Desktop::globalWindowController()->updateSuspendedStates();
+
     if (OLDWORKSPACE && OLDWORKSPACE->type() == Workspace::eWorkspaceType::SPECIAL && OLDWORKSPACE->getWindowCount() == 0 && *PCLOSEONLASTSPECIAL) {
         if (const auto PMONITOR = OLDWORKSPACE->m_monitor.lock(); PMONITOR)
             PMONITOR->setSpecialWorkspace(nullptr);
```

### B と既存の移動処理との整合性、副作用

ソースから確認した。実行しての確認はまだない。

- **走る条件。** `moveToWorkspace()` は、移動先がないか同じワークスペースなら最初に戻る。ドラッグ中のポインター移動ごとには走らず、所属が変わったときだけ走る。
- **既存の移動との重複。** `moveWindowToWorkspace()` では、この再計算の後に既存の再計算がもう一度走る。2 回目は値が変わらず、`CWindow::setSuspended()` は同じ値なら何もしない。
- **負荷。** マップ済みウィンドウを一巡する O(N) の処理を、移動 1 回につき 1 回足す。値が変わったウィンドウにだけ送信を予定し、同じイベントループ内の変更は PR #14227 の集約で一つの `configure` にまとまる。
- **途中の値。** ショートカットで移動先へ追従する場合、移した直後は移動先がまだ非表示のため、一度 `suspended` が付く。その後の `changeWorkspace()` の再計算で外れる。これは既存の `moveWindowToWorkspace()` の再計算でも起きていることで、送信は集約される。
- **可視性が確定した後か。** `changeWorkspace()` のピン留めの移動は、ワークスペースの可視性を更新した後に走るため、正しい値になる。マップ時は `m_workspace` に直接代入するためこの関数を通らず、未マップのウィンドウは再計算の対象外。
- **再入。** `updateSuspendedStates()` はウィンドウの状態を読んで `setSuspended()` を呼ぶだけで、ウィンドウの一覧やワークスペースを変えない。`moveToWorkspace()` を呼び返すこともない。
- **特殊ワークスペース。** 空になった特殊ワークスペースを閉じる処理（直後の `setSpecialWorkspace(nullptr)`）は、閉じた後でもう一度再計算する。

### 回帰テスト

Hyprland のテスト（hyprtester）に `dragAcrossWorkspaceSwitchResumesWindow` を追加した（`hyprtester/src/tests/main/drag.cpp` に 48 行）。テスト用プラグインには、`m_suspended` を確かめる `expect_window_suspended` を追加した（`hyprtester/plugin/src/main.cpp` に 16 行）。

1. Kitty を浮動にして置き、`suspended` が付いていないことを確かめる。
2. ボタンを押してドラッグを始め、ドラッグ中であることを確かめる。
3. `hl.dsp.focus({ workspace = '2' })` で切り替える。ドラッグが続き、ウィンドウに `suspended` が付いていることを確かめる。スクロールのバインドと同じく `Actions::changeWorkspace()` を通る。キー入力ではドラッグが終わるため使えない。
4. ポインターを動かし、ウィンドウがワークスペース 2 に移り、`suspended` が外れていることを確かめる。修正前はここで失敗するはず（推定。未実行）。
5. ボタンを離し、ドラッグが終わって `suspended` がないことを確かめる。

### 確認できたことと未確認のこと

| 区分 | 内容 |
| --- | --- |
| 確定（ソース） | 上のドラッグ中の順序。3 で再計算しないこと。ショートカットの経路では再計算すること。スクロールのバインドはドラッグを終えず、キーとボタンは終えること。v0.57.2 と main で同じこと |
| 確定（実機、ユーザーの確認） | ドラッグ中のスクロールでの切り替えで起き、ショートカットでの移動では起きない。Mission Center（GTK4）の `GDK_DEBUG=events` で、`focused` と `suspended` の同時通知が続く |
| 確定（ビルド） | main で `Window.cpp` をコンパイルし、警告なし。テストの 2 ファイルは構文の確認のみ。clang-format（Hyprland の設定）で差分なし。v0.57.2 には `git apply --check` で適用でき（2 行のずれのみ）、使う関数とヘッダーが同じことを確認。v0.57.2 でのビルドはしていない |
| 推定 | 実機の停止がこの経路によること（ログのポインター座標がドラッグを示す）、Swiftify の停止中の状態配列に `suspended` が含まれていたこと（同じ組み合わせは GTK4 で確認済み）。#15995 の報告者も同じ観察を書いている（第三者の記述で、検証していない） |
| 行わない | hyprtester の実行、Hyprland 全体のビルド、修正版での実機確認。修正は上流に任せる方針のため。テストは修正前に 4 で失敗するはずだが、確かめていない |

報告はユーザーが、Hyprland の Discussions のテンプレートに沿って本人の言葉で書く（利用者は Issue を作れない）。再現手順、実機ログ、ソースの位置、関連する既存の報告は[報告資料](upstream/hyprland-drag-suspended-report.md)にまとめた。差分は未検証であることを明記し、採否を上流に委ねる。

### Swiftify 側の試作（中断中）

上流での修正を優先するため、候補 A の試作を中断した。ローカルの専用ブランチ `experiment/wayland-suspended-workaround` に保存し（push していない）、`integration` には含めない。既定では無効にしてある。

- `SWIFTIFY_WAYLAND_SUSPENDED` で選ぶ。`log` は状態を記録するだけ、`strip` は `suspended` を除いて元と変更後の状態を記録する、`xdg-v5` は `xdg_wm_base` を版 5 で Qt に見せる。未設定なら呼び出しをそのまま libwayland に渡す。
- 単体テスト 27 件が通った（リスナーの共有、上限、並行登録、版の制限、記録）。
- 未実施: 実機での確認。非表示時の CPU・GPU の使用率、描画回数、メモリの比較。「最大で 1 フレームと 100 ms」の推定の実測。

`strip` と `xdg-v5` の比較（ソースから整理）:

| 観点 | `strip` | `xdg-v5` |
| --- | --- | --- |
| プロトコル | 受け取った状態を書き換える | 版 5 として正規に結合する。Hyprland は版 5 のクライアントに `suspended` を送らない |
| 失うもの | なし（`suspended` 以外はそのまま） | 版 6 で増えたのは `suspended` だけなので、Qt 6.12.1 では失うものはない。Qt が版 7 の状態（`constrained_*`）を使うようになると失う |
| 診断 | 元の状態と変更後の状態を記録できる | `suspended` が届かないため、観測できない |
| 負荷 | `configure` ごとに配列を複写する（32 要素まではスタック上） | なし |
| 仕組み | どちらも `wl_proxy_add_listener` の差し替えを使う | 同左 |

採否は、上流での修正状況を見て改めて判断する。
