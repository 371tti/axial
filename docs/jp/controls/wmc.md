# WMC によるウィンドウの検索と配置

[目次](../index.md) · [コマンド一覧](../reference/wmc.md) · [編集キー](../reference/keys.md#パレット内)

**Mod + /** で空のコマンド欄を開きます。Mod は既定で Super です。

## 検索と確定

- **Mod + M** → `ala` → **Tab** → **Enter** で、Alacritty が見える位置までカメラを動かします（`move`）。
- 最初のキーを **Mod + C** に替えると、カメラを動かさず Alacritty を今の画面いっぱいに広げます（`call`）。

[窓まで移動する](../../assets/move.mp4) [窓を呼び出す](../../assets/call.mp4)

**Tab / Shift + Tab** で候補を順送り・逆送りできます。名前が同じ窓は [`title:` や `pid:`](../reference/wmc.md#検索と指定) で絞り込みます。**↑ ↓** で選ぶ場合は **Enter** で補完し、もう一度押すと実行します。クリックでも補完できます。

`(` と `"` は対で入り、選択中の文字を囲めます。**Esc** で選択を解除し、未選択なら実行せずに閉じます。IME 変換中の **Enter** は文字の確定だけに使います。

## 左右・上下の分割

Chromium と Alacritty を開き、**Mod + C** → `chr` → **Tab** → `|` → `ala` → **Tab** と入力します。左が Chromium、右が Alacritty なら **Enter** で確定します。`|` を `/` に替えると下が Chromium、上が Alacritty です。

[左右に並べる](../../assets/split.mp4) [上下に並べる](../../assets/vertical.mp4)

プレビューの数字は列数と行数です。配置が変わった場合は、確定前に再確認します。[配置式](../reference/wmc.md#配置式)で空きや重なりも指定できます。

## 履歴と情報表示

- **Mod + /** → **↑** で直前のコマンドを編集できます。履歴は Seat ごとに残り、閉じた窓を含む項目は消えます。
- **Mod + /** から `info chr` → **Tab** → **Enter** で Chromium の情報を、`info stats` → **Enter** で[描画統計](../development/performance.md)を表示します。**Enter** で更新し、**Esc** で入力欄に戻ります。

[直前のコマンドを呼び出す](../../assets/history.mp4) [窓の情報を確認する](../../assets/info.mp4)
