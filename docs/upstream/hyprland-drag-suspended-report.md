# Hyprland への報告資料: ドラッグ中のワークスペース切り替えで `suspended` が残る

Hyprland の修正は上流のメンテナーに任せる。報告はユーザー本人が書いて投稿する。この資料は報告に必要な事実をまとめたもので、投稿用の文面ではない。調査の経緯と根拠の詳細は[描画診断](../wayland-workspace-rendering.md#hyprland-のドラッグ経路での再計算漏れ)に記した。

## 投稿の前提（Hyprland の決まり）

- 利用者は Issue を作れない。Issue のテンプレートは、Discussions へ行くよう指示し、作られた Issue を閉じる確認だけを求める。不具合は Discussions の不具合用テンプレートで報告する。今回の内容には、ウィンドウ管理の不具合のテンプレート（`bugs-window-management.yml`）が近い。
- テンプレートは、AI を使わず本人の言葉で書くよう求めている。「自分の手と言葉で書いた」ことを確認するチェック項目が必須になっている。この資料の文は、そのまま使わない。
- 必須の項目は、Hyprland の版、不具合の内容、再現手順、確認のチェック項目（既存の Discussion と Issue を全て検索したこと、行動規範に同意すること、本人の言葉で書いたこと）。退行かどうかと添付は任意。

[Issue のテンプレート](https://github.com/hyprwm/Hyprland/blob/c67d43fcccce7b6dfdbbcf8b2c9e5826ef3c6a43/.github/ISSUE_TEMPLATE/bug.yml) · [ウィンドウ管理の不具合のテンプレート](https://github.com/hyprwm/Hyprland/blob/c67d43fcccce7b6dfdbbcf8b2c9e5826ef3c6a43/.github/DISCUSSION_TEMPLATE/bugs-window-management.yml)

## 項目ごとの事実

| 項目 | 事実 |
| --- | --- |
| Hyprland の版 | 2026-12-04 時点の `hyprctl version` の出力は `Hyprland 0.57.2 built from branch v0.57.2 at commit 11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947 clean`。パッケージは CachyOS の `hyprland 0.57.2-2.1`。投稿時に取り直す |
| 退行か | 分からない。ドラッグの経路で正しく動いていた版は確認していない |
| 環境 | CachyOS、Lua 設定、単一モニター。影響を受けたクライアントは Qt 6.12.1（`qt6-base`、`qt6-wayland` 6.12.1-1.1）の Swiftify と Kitty 0.51.1 |
| 起きること | 表示中のウィンドウが描画を止める。入力は届く（Swiftify ではボタンが反応する）。別のワークスペースへ切り替えて戻すと直る |
| 起きない操作 | ショートカットキーで別のワークスペースへ移すと正常 |
| 状態の直接の確認 | Mission Center（GTK4）を `GDK_DEBUG=events` で起動すると、`focused`（xdg の `activated`）と `suspended` が同時に通知され続けた（ユーザーが実機で確認）。GTK4 は `suspended` で描画を止めないため、Mission Center の表示は止まらない |

## 再現手順

使っているバインドは次のとおり。Hyprland の設定例（`example/hyprland.lua`）にも同じ組み合わせがある（切り替え先は `e+1`、`e-1`）。

```lua
hl.bind(mainMod .. " + mouse:272", hl.dsp.window.drag())
hl.bind(mainMod .. " + mouse_down", hl.dsp.focus({ workspace = "m-1" }))
hl.bind(mainMod .. " + mouse_up",   hl.dsp.focus({ workspace = "m+1" }))
```

1. ワークスペースにウィンドウを開く（Swiftify で確認済み。Kitty でも止まることは確認済みだが、この手順で止まるかは投稿前に確かめる）。
2. Super キーと左ボタンでウィンドウを掴み、そのまま押し続ける。
3. 押したまま、Super キーとスクロールで隣のワークスペースへ切り替える。
4. マウスを少し動かす。掴んでいるウィンドウが、表示中のワークスペースへ移る。
5. ボタンを離す。

ウィンドウは表示されたまま、描画が止まる。Kitty なら入力しても表示が変わらない。4 で動かさずに離した場合は確かめていない。

## 実機ログ（Swiftify、2026-12-03 22:13 JST）

`WAYLAND_DEBUG=client` で取った記録（リポジトリには含めない）。時刻は UTC。下の抜粋ではキューの表示（`{Default Queue}`）を省いた。この試行では操作の種類を控えていなかったが、ポインターの座標がドラッグを示している。13:13:29.815 から 30.423 まで、`motion` が約 7.5 ms ごとに届き続けた。一方で、ウィンドウ内の座標は、952×1149 のウィンドウのほぼ中央（476, 574）から動かなかった。ウィンドウがポインターと一緒に動いていたことになる（推定）。

```text
[13:13:29.785643] xdg_toplevel#50.configure(952, 1149, array[24])
[13:13:29.815047] wl_pointer#29.motion(16005757, 475.08593750, 574.03906250)
[13:13:29.943180] wl_pointer#29.motion(16005885, 475.51562500, 574.91015625)
[13:13:29.950611] wl_keyboard#28.leave(53465, wl_surface#45)
[13:13:29.950625] wl_pointer#29.leave(53467, wl_surface#45)
[13:13:29.950640] xdg_toplevel#50.configure(952, 1149, array[24])
[13:13:29.980698] wl_keyboard#28.modifiers(53469, 64, 0, 0, 0)
[13:13:29.980987] wl_pointer#29.enter(53471, wl_surface#45, 476.39453125, 573.91015625)
[13:13:29.981048] xdg_toplevel#50.configure(952, 1149, array[28])
[13:13:30.423087] wl_pointer#29.motion(16006365, 476.09765625, 574.42578125)
[13:13:30.513557] xdg_toplevel#50.configure(1900, 1145, array[28])
[13:13:46.008511] xdg_toplevel#50.configure(945, 1145, array[24])
```

| 時刻 | 記録 | 対応する処理（推定） |
| --- | --- | --- |
| 29.785〜29.943 | 寸法が変わり、ポインターがウィンドウの中央に来て、そのまま動く | ドラッグの開始と移動 |
| 29.950 | キーボードとポインターが離れ、6 状態の `configure` | スクロールでの切り替え。`activated` が外れ、`suspended` が付いた |
| 29.981 | Super キーを押したまま入り直し（修飾キー 64）、7 状態の `configure` | 次のポインター移動で表示中のワークスペースへ移り、フォーカスが戻って `activated` が付いた。`suspended` は残った |
| 29.988〜30.423 | 中央の座標のまま `motion` が続く | ドラッグの続き |
| 30.513 | タイルの寸法の `configure`、7 状態のまま | ボタンを離し、レイアウトに戻った。`suspended` は残った |
| 46.008 | 6 状態の `configure`。1 ms 後に露出に戻り、3 ms 後に描画が再開 | ワークスペースを切り替えて戻し、再計算された |

- 描画は 13:13:29.958 から 46.009 までの 16.05 秒止まった。この間、Qt はウィンドウを未露出として扱い、`frame` と `attach` を送らなかった。フレームコールバックのタイムアウトは 0 件だった（Qt のログで確認）。
- `WAYLAND_DEBUG` は状態配列をバイト長でしか出さない。Swiftify の記録で `suspended` が含まれていたことは、状態の数と Qt の反応からの推定で、配列の中身は読んでいない。同じ組み合わせ（`activated` と `suspended`）が届くことは、下の Mission Center の確認で名前として確かめられている。ボタンとスクロールは Hyprland が処理するため、クライアントのログには出ない。
- Hyprland はこのウィンドウに常に tiled の 4 状態と `maximized` を付けるため、5 状態が基準になる（[状態配列の読み方](../wayland-workspace-rendering.md#状態配列の読み方)）。

## Mission Center（GTK4）での状態の確認

Mission Center（GTK4）を `GDK_DEBUG=events` で起動すると、`focused`（xdg の `activated`）と `suspended` が同時に通知され続けた（ユーザーが実機で確認）。GTK4 は `configure` の状態を名前で出力するため、Hyprland がフォーカスを持つウィンドウに `activated` と `suspended` を同時に送り続けていることを、Qt を介さずに確かめられる。GTK4 は `suspended` で描画を止めないので、Mission Center の表示は止まらない。止まるかどうかの違いはクライアントの反応で、受け取る状態は同じ。

- 報告に添えるなら、`GDK_DEBUG=events` の出力のうち、`focused` と `suspended` が並ぶ行と、その直前の操作（ドラッグ中のスクロールでの切り替えか）を書き添える。出力と操作の記録は、この資料には含めていない。
- 補足として、Qt のアプリを `QT_LOGGING_RULES='qt.qpa.wayland.debug=true'` で起動すれば、Qt 6.12.1 もデバッグ出力に `suspended` の値を書く。

## 原因候補のソースの位置

v0.57.2 と main（c67d43f）で順序は同じ。リンクは v0.57.2、括弧内は main の行。

| 段階 | 位置 | 内容 |
| --- | --- | --- |
| スクロールのバインド | [`hl.focus` の workspace](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/lua/bindings/LuaBindingsDispatchers.cpp#L1137-L1147) → [`Actions::changeWorkspace(const std::string&)`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L1093-L1099) → [`Actions::changeWorkspace(PHLWORKSPACE)`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L1027-L1056) | `CMonitor::changeWorkspace(ws, false, true)` を呼ぶ |
| ドラッグは終わらない | [`onKeyEvent`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/keybinds/Manager.cpp#L223) と [`onMouseEvent`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/keybinds/Manager.cpp#L356) は `endDragTarget()` を呼ぶ。[`onAxisEvent`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/keybinds/Manager.cpp#L312-L346) は呼ばない | スクロールのバインドではドラッグが続く |
| 切り替え | [`CMonitor::changeWorkspace`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp#L1330-L1422)（main は L1344-L1436） | 可視性を入れ替え、最後に `updateSuspendedStates()`。掴んでいるウィンドウは旧ワークスペースにあるため `suspended` が付く |
| 所属の変更 | [`CDragStateController::mouseMove`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/supplementary/DragController.cpp#L490)（main は L508）→ [`CWindowTarget::assignToSpace`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/layout/target/WindowTarget.cpp#L260-L273)（main は L266-L279）→ [`CWindow::moveToWorkspace`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/view/window/Window.cpp#L450-L491)（main は L455-L489） | 表示中のワークスペースへ移るが、再計算しない |
| 判定 | [`updateSuspendedStates`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L29-L36) | 非表示、ワークスペースなし、ワークスペースが非表示のいずれかなら `suspended` |
| 正常な経路（比較） | [`Actions::moveToWorkspace`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/config/shared/actions/ConfigActions.cpp#L383-L420) → [`moveWindowToWorkspace`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/desktop/state/GlobalWindowController.cpp#L38-L88) | `moveToWorkspace()` の後に `updateSuspendedStates()` を呼ぶ。ショートカットでの移動はこちら |
| 送信 | [`CXDGToplevelResource::setSuspeneded`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp#L460-L494) | 版 6 以上のクライアントに送る |

## 修正案（未検証）

- 内容: `CWindow::moveToWorkspace()` で所属を変えた後に `updateSuspendedStates()` を呼ぶ（1 行）。[差分](hyprland-drag-suspended.patch)には、hyprtester の回帰テスト `dragAcrossWorkspaceSwitchResumesWindow` と、テスト用プラグインの `expect_window_suspended` も含む。
- 確かめたこと: main で `Window.cpp` を警告なしでコンパイルした。テストの 2 ファイルは構文だけを確かめた。clang-format の差分はない。v0.57.2 にも適用できる。
- 確かめていないこと: hyprtester の実行、修正版の Hyprland の起動、実機での効果。どれも行わない方針で、判断はメンテナーに委ねる。
- ほかの直し方: ドラッグの処理だけで再計算する案、ウィンドウ 1 つ分だけ再計算する関数を足す案がある（[比較](../wayland-workspace-rendering.md#修正案の比較)）。

## 関連する既存の報告

2026-12-04 に検索した。投稿の直前にもう一度検索する。

| 報告 | 状態 | 関係 |
| --- | --- | --- |
| [discussion #15995](https://github.com/hyprwm/Hyprland/discussions/15995) | クローズ | 同じ操作で、マウスの解放バインドが落ちる別の不具合。末尾で「同じ操作で `suspended` が残る」別件に触れているが、その報告は公開されていない。AI で書いた投稿として書き直しを求められた |
| [discussion #15996](https://github.com/hyprwm/Hyprland/discussions/15996) | 未解決 | #15995 の解放バインドの件の続き。`suspended` には触れていない |
| Issue #15994 | クローズ | #15995 と同じ内容 |
| [discussion #14224](https://github.com/hyprwm/Hyprland/discussions/14224) | クローズ（PR #14227 で修正） | ワークスペースに戻っても `suspended` が外れない。状態の送信の修正で、ドラッグの経路は扱っていない |
| [Hyprland #7191](https://github.com/hyprwm/Hyprland/issues/7191) | 解決（PR #7396） | 移動時の再計算を `moveWindowToWorkspace()` に足した。ショートカットの経路はこの修正で正しく動く |
| [discussion #15953](https://github.com/hyprwm/Hyprland/discussions/15953) | 未解決 | モニターの抜き差しで `suspended` が残る別の経路 |

## 投稿前の確認

- 本人の言葉で書く。この資料やログの解釈をそのまま貼らない。
- 修正案は未検証であることを明記し、採否を上流に委ねる。
- 添付するログに、ホームディレクトリのパスなど環境に由来する情報が含まれていないか確かめる。
- `hyprctl version` を取り直し、新しい版が出ていればその版でも起きるかを確かめる。
