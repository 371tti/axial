# 症状から切り分ける

[English](../../en/troubleshooting/problems.md) · [目次](../index.md)

最初に、同じ操作がどこまで届いたかを確認します。起動は設定 → GPU → 物理出力、入力は Seat → アプリ → IME、RD は認証 → 映像 → 入力の順です。

```sh
axial --version
axial --check-config
axial --list-gpus
journalctl --user -b -g 'axial|Xwayland|portal'
```

## ログイン・表示

| 症状 | 確認と対処 |
|---|---|
| 背景だけで何も出ない | **Super + /** でパレットが開けば本体は動作中。**Super + Enter** は Alacritty が必要。[シェルの起動](../configuration/programs.md) |
| 画面配置を変えたら見えない | 設定画面からの試用なら確定せず15秒待つ。[出力名と反映時期](../configuration/displays.md) |
| 4K で左右が同じ、帯状に崩れる | 同じ端子で 30 / 60 Hz を比較。起動ログの `GBM scanout` と実画面を確認。キャプチャが正常でも表示経路は別。[実機検査](../development/testing.md) |
| ログアウト後に SDDM が戻らない | 次回は保存後、現地の **Ctrl + Alt + Esc** で終了。前回の `journalctl -b -1 -u sddm` で `sddm-helper` の SIGTERM を確認 |
| モニターを外すと DMS が落ちる | Axial 更新後に再ログイン。同じセッションで `dms run` するとパネルを再起動できる。ロック解除には使えない |

## アプリと入力

- **クリックが通らない**　DMS の Island 間だけならバーの **Scroll on empty strip** をオフにします。空白部分のスクロールも背後に届きます。
- **Electron が別の Seat に反応しない**　全キーとボタンを離し、操作したい Seat でクリックします。同じ接続の窓も一緒に切り替わります。[入力の所有者](../controls/wmc.md)を確認します。
- **VS Code や Edge が別のデスクトップに開く**　既存プロセスとの合流を疑います。Axial 内の端末から別プロファイルで起動して比較します。
- **OBS が起動しない**　`eglCreateWindowSurface failed` とメモリ上限の同時発生を確認します。起動できても共有候補が空なら [Portal と取得権限](../integrations/sharing.md)を確認します。

<a id="gtk-clipboard"></a>
### Seat を替えても前の画像が貼られる

Wayland 版 GTK 3 は同じプロセス内で前のコピー元を参照し続ける場合があります。貼り付け先を Seat ごとに別プロセスで開いて比較してください。[クリップボードと IME](../integrations/desktop.md)

## 遠隔操作

| どこで止まるか | 次に確認すること |
|---|---|
| 接続前 | [両端の版・鍵・UDP ポート](../integrations/rd.md)を照合。ログイン画面と利用者の RD では鍵もアカウントも別 |
| 一覧取得後 | `--probe --viewport NAME` で制御応答と最初の復号を確認。Windows で緑一色なら更新後の `D3D11 AV1` ログと実表示を比較 |
| 日本語入力 | Windows で半角／全角が初回しか効かなければ Shell から切り替える。記号だけずれる場合は配列を照合。物理ロック中だけ起きる場合は Fcitx5 の D-Bus と Wayland 経由を分けて記録 |

報告には版、GPU・ドライバー、解像度と Hz、対象 Seat、起きる最短手順、期待した結果と実際の結果、同じ時刻のログを添えます。[既知の課題](../../../todo.md)
