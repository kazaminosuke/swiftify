# Hyprland のワークスペース移動後に描画が止まる場合の診断

## 実機で確認されている症状

CachyOS の Hyprland で Swiftify 自体を別ワークスペースへ移すと、ウィンドウサイズが同じ場合にも表示異常が続く。表示の背後にあるボタンは反応し、別のワークスペースに切り替えて戻ると表示は復旧する。手動リサイズと隣のウィンドウ追加によるリサイズでは発生していない。同一ワークスペース内の位置移動は比較試験に含める。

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

見るべき分岐は、復帰側の `configure` と `expose` が届くか、入力後に Qt の同期と swap が増えるか、`damage` と `commit` を受けたコンポジターが表示を更新するかの三点。CachyOS の Hyprland と実機 GPU 上で持続的な表示異常を再現し、原因を特定する作業は未検証。
