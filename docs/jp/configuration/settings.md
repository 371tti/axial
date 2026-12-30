# 設定画面と YAML

[English](../../en/configuration/settings.md) · [目次](../index.md)

**Super + /** で [WMC](../controls/wmc.md) を開き、`settings` と入力して **Enter** を押します。端末では `axial settings` を実行します。すでに設定画面が開いていれば、同じ Wayland セッションの編集中のページに戻ります。

![設定画面で枠と角をプレビュー](../../assets/screenshots/settings.png)

**Search settings** に `Hybrid` と入力して **Enter** を押すと、同期方式を選ぶページに移動します。数値欄は **Enter** かフォーカス移動で確定、**Esc** で入力を取り消します。項目の横の戻る矢印で既定値に戻せます。

| ページ | 手順 |
|---|---|
| Appearance · Motion · Viewport | [配色、動き、ウィンドウの配置](appearance.md) |
| Graphics | [配置、起動時の GPU、同期](displays.md) · [シェーダー](shaders.md) |
| Keyboard · Shortcuts · Input seats | [配列、キー割り当て、機器の共有](input.md) |
| Applications · Session · Remote access | [起動コマンド、権限、接続](programs.md) |

## 保存と試用

- 通常の変更は操作が止まると自動保存されます。**Applies when Axial restarts** の項目は次回起動まで現在の値を使います。
- **Arrange displays** と **Scheduling** は **Apply** で試用します。表示と操作を確認して 15 秒以内に **Keep changes** を押します。**Revert**、**Esc**、ウィンドウを閉じる、時間切れのいずれでも元に戻ります。試用前の編集は **Reset** またはページ移動で破棄できます。
- **Edit config.yaml** で同じファイルを外部エディターで開けます。外部の更新は自動で読み直します。競合時の **Discard edits** は画面の未保存の変更を捨て、ファイルの内容を採用します。YAML を直接保存すると試用はありません。

![試用中の確認画面](../../assets/screenshots/confirm-settings.png)

## ファイルの選択と検証

保存先は `$XDG_CONFIG_HOME/axial/` です。変数が未設定か相対パスなら `~/.config/axial/` です。必要なファイルに変更する項目だけを書きます。[設定キー一覧](../reference/config.md)で型・既定値と反映時期を確認できます。

| ファイル | 用途 | 検証 |
|---|---|---|
| [config.yaml](../../../config.yaml) | Axial 本体と設定画面 | `axial --check-config` |
| [wmc.yaml](../../../wmc.yaml) | [パネル](../controls/wmc.md)と名前表示 | `axial wmc --check-config` |
| [rd.yaml](../../../rd.yaml) | [RD サーバー](../integrations/rd.md)のポートと映像 | `axial-rd-server --check-config` |

`--print-config` に替えると既定の YAML を表示します。`--config FILE` はそのコマンドが読むファイルだけを指定し、検証時にそのファイルがなければエラーになります。次は作業用コピーを確認する例です。画面やポートを開かないため、接続機器やポートの空きは別途確認します。

```sh
axial --check-config --config ./config.yaml
```

別のファイルを画面で編集するには設定画面を閉じてから `axial settings --config FILE` を実行します。実行中のセッションが監視するファイルは切り替わりません。Mod とグリッドは [CLI](../reference/cli.md)、`AXIAL_MOD` / `AXIAL_GRID`、YAML、既定値の順に優先します。画面取得と GPU も CLI の指定が優先です。

## 再読み込み

保存後、全 Seat のキーとボタンを離し、ジェスチャーを終えると反映されます。デスクトップ通知または標準エラー出力に、反映した項目と再起動待ちの項目が出ます。検証や適用準備に失敗すると、実行中の設定を維持して理由を表示します。`wmc.yaml` の読み込みだけが失敗した場合は、以前の名前表示を保って警告します。

監視できないディレクトリ、シンボリックリンクの参照先、パレットや Slang ファイルだけを変更した場合は `kill -HUP <PID>` で Axial 本体に再読み込みを指示できます。`<PID>` は対象セッションのプロセス番号に置き換えます。
