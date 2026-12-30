# WMC によるウィンドウの検索と配置

[目次](../index.md) · [コマンド一覧](../reference/wmc.md) · [編集キー](../reference/keys.md#パレット内)

| キー（Mod は既定で Super） | 初期入力 | 操作 |
|---|---|---|
| Mod + M | `move` | [▶ 窓までカメラを移動](../../assets/move.mp4) |
| Mod + C | `call` | [▶ 今の画面に窓を呼び出す](../../assets/call.mp4) |
| Mod + / | 空欄 | コマンドの選択 |

## 検索と確定

**Mod + M** → `ala` → **Tab** → **Enter** で Alacritty に移動します。最初のキーを **Mod + C** に替えると Alacritty を呼び出します。同名の窓は [`title:` や `pid:`](../reference/wmc.md#検索と指定) で絞り込めます。

- **Tab / Shift + Tab** で候補を順送り・逆送りできます。**↑ ↓** で選んだ場合は **Enter** で補完、もう一度押すと実行します。クリックでも補完できます。
- **Esc** は選択中なら選択を解除し、未選択なら実行せずに閉じます。IME 変換中の **Enter** は文字の確定だけに使います。

![move と call、左右・上下の分割](../../assets/window-wmc.svg)

## 左右・上下の分割

[▶ 左右に並べる](../../assets/split.mp4)　Chromium と Alacritty を開き、**Mod + C** → `chr` → **Tab** → `|` → `ala` → **Tab** と入力します。左が Chromium、右が Alacritty なら **Enter** で確定します。配置が変わった場合はプレビューを再確認します。

![確定前の左右分割。数字は列数と行数](../../assets/screenshots/layout-preview.png)

[▶ 上下に並べる](../../assets/vertical.mp4)　`|` を `/` に替えると下が Chromium、上が Alacritty です。[配置式](../reference/wmc.md#配置式)で空きや重なりも指定できます。

## 履歴と情報表示

- [▶ 履歴の呼び出し](../../assets/history.mp4)　**Mod + /** → **↑** で直前のコマンドを編集できます。履歴は Seat ごとに残り、閉じた窓を含む項目は消えます。`(` と `"` は対で入り、選択中の文字を囲めます。
- [▶ 窓の情報](../../assets/info.mp4)　**Mod + /** から `info chr` → **Tab** → **Enter** で Chromium の情報を、`info stats` → **Enter** で[描画統計](../development/performance.md)を表示します。**Enter** で更新し、**Esc** で入力欄に戻ります。
