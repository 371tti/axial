# 設定とデスクトップ環境

[English](../../en/guide/settings.md) · [目次](../index.md)

[設定画面と YAML](../configuration/settings.md) · [設定キー一覧](../reference/config.md)

## 設定画面

[設定を開く・項目を検索する](../configuration/settings.md)

### 変更が反映されるタイミング

[保存・試用・取り消し](../configuration/settings.md#保存と試用)

### アプリと起動キー

[端末・撮影・メディアキーを割り当てる](../configuration/programs.md#アプリと起動キー)

## 設定ファイルの選び方

[3 種類の YAML を選んで検証する](../configuration/settings.md#ファイルの選択と検証)

## コマンドの使い分け

[コマンドと起動引数](../reference/cli.md)

## セッションの設定

[再読み込みとエラーの確認](../configuration/settings.md#再読み込み) · [設定キー一覧](../reference/config.md)

<a id="single-seat-apps"></a>
### 一つの Seat しか扱えないアプリ

[新しい接続に主 Seat だけを公開する](../configuration/programs.md#seat-が一つしか扱えないアプリ)

### セッションとシェル

[シェルの起動と補助アプリの権限](../configuration/programs.md#セッションとシェル)

### リモートアクセス

[画面取得・RD・MCP を切り替える](../configuration/programs.md#リモートアクセス)

### ウィンドウの起動サイズ

[初期サイズの指定と丸め方](../configuration/appearance.md#起動と復元)

### 起動と復元の位置

[空きを探す・ずらす・中央に重ねる](../configuration/appearance.md#起動と復元)

### タイトルバー

[アプリのタイトルバーを使う](../configuration/appearance.md#配色と枠)

### X11 アプリを使う

[Xwayland の導入と接続確認](../integrations/desktop.md#x11-アプリ)

## ショートカット

[キーの記録・方向キーの変更・競合の解消](../configuration/input.md#キーを変更する)

### アプリのグローバルショートカット

[Seat ごとに許可を与える・取り消す](../configuration/input.md#アプリへの許可)

## ウィンドウの外観

[配色・動き・配置](../configuration/appearance.md)

### ウィンドウの角丸

[角の半径と画面端での動作](../configuration/appearance.md#配色と枠)

### 非フォーカス枠

[非フォーカス枠の色と表示を変える](../configuration/appearance.md#配色と枠)

## 描画の同期

[フレーム通知の方式・周期・余裕を試す](../configuration/displays.md#描画の同期)

## アニメーション

[動きを減らす・加減速を試す](../configuration/appearance.md#動きを減らす)

### ズームアウト中の更新頻度

[等倍枠外のフレーム通知を制限する](../configuration/appearance.md#縮小中の更新)

## Shell の配色に合わせる

[固定色とデスクトップ配色を切り替える](../configuration/appearance.md#配色と枠)

## 枠とグリッドのシェーダー

[作例の有効化と検証](../configuration/shaders.md) · [Slang 関数の入出力と最小例](../api/shader.md)

## 物理入力の Seat

[機器を割り当てる・共有する](../configuration/input.md#機器の共有)

### キーボード 1 台とマウス 2 台を使う

[マウスで入力先を切り替える](../configuration/input.md#機器の共有)

### 予備 Seat の数

[予備枠の使い方と不足時の動作](../configuration/input.md#予備枠)

### 設定ファイルで割り当てる

[共有デバイスの YAML 例](../configuration/input.md#機器の共有)

## キーボードと日本語入力

[XKB の配列とリピート](../configuration/input.md#キーボード) · [Fcitx5 と Mozc](../integrations/desktop.md#fcitx5-と-mozc)

## シェルとアプリの起動

[アプリの起動・セッション権限](../configuration/programs.md)

### Dux Modular Shell（DMS）の設定例

[DMS の導入とキー設定](../integrations/desktop.md#dux-modular-shell)

<a id="dms-notifications"></a>

[DMS の通知本文を表示する](../integrations/desktop.md#dux-modular-shell)

### VS Code や Edge が別のデスクトップに開く場合

[プロファイルを分けて起動する](../configuration/programs.md#別のデスクトップに開く場合)

## 複数の物理出力

[配置・回転・描画 GPU・起動時の画面選択](../configuration/displays.md)
