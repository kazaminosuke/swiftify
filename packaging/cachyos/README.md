# Swiftify（CachyOS 向けユーザーインストール）

Spotify を無効にした Release ビルドです。CachyOS の Qt 6 をそのまま使い、root 権限なしで現在のユーザーにインストールします。

## インストール・更新

```sh
./install.sh
```

同じ操作で更新もできます。アプリ本体は `~/.local/opt/swiftify` に丸ごと置き換え、`swiftify` コマンド（`~/.local/bin/swiftify`）、アプリケーションランチャーの項目、アイコンを `~/.local` に登録します。設定（`~/.config/Swiftify`）、データ（`~/.local/share/Swiftify`）、キャッシュ（`~/.cache/Swiftify`）、キーリングに保存した YouTube Music の接続は変更しません。起動中に更新した場合は、終了して起動し直すと新しい版になります。

## 起動

アプリケーションランチャーで「Swiftify」を選ぶか、ターミナルで `swiftify` を実行します。通信なしでローカル音楽だけを開く場合は `swiftify --local-only` です。

曲のメニューの「歌詞ツール」で、歌詞の翻訳、読みがな、AI によるタイミング補正ができます。翻訳とタイミング補正に使うモデルは、最初に使うときか「設定」→「AI」でダウンロードします。GPU を使うビルドには `vulkan-icd-loader` が必要です。

## アンインストール

```sh
./uninstall.sh
```

アプリ本体、コマンド、ランチャー項目、アイコンを削除します。設定・データ・キャッシュ・接続は残るので、再インストールするとそのまま使えます。YouTube Music の接続を消す場合は、アンインストール前に「設定」→「アカウント」→「接続を解除」を使います。

## 必要なパッケージ

`qt6-base`、`qt6-declarative`、`qt6-wayland`、`qcoro`、`libsecret`、`libpulse`、`alsa-lib`、`openssl`。アカウント接続には Firefox を使います。CachyOS の Qt がマイナーバージョン以上更新されたら、ソースから `tools/build-cachyos-release.sh --install` で再ビルドしてください。
