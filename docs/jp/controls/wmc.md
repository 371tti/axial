# 名前で探す、呼ぶ、並べる

[English](../../en/controls/wmc.md) · [目次](../index.md)

**Mod + M** で窓の場所へ移動。**Mod + C** で窓を今の画面へ呼びます。どちらも名前の一部を入力 → **Tab** で候補を補完 → **Enter** で確定します。**Esc** で取り消せます。

[![move と call で動くもの、左右・上下の分割](../../assets/window-wmc.svg)](../../assets/call.mp4)

## 設定と端末を左右に並べる

両方の窓を開き、**Mod + C** → `axial` → **Tab** → `|` → `ala` → **Tab**。左が設定、右が端末になったら **Enter**。プレビューの数字は列数と行数です。`|` を `/` に替えると先に選んだ窓が下です。

![確定前の左右分割](../../assets/screenshots/layout-preview.png)

## 配置を変えずに調べる

**Mod + /** からコマンドを入力します。

- `info` の後に窓を選ぶと、プロセス、フォーカス中の Seat、入力の所有者が分かります。
- `info stats` は約1秒ごとに描画を集計します。静止時の負荷は別の画面から `info stats viewport:` → **Tab** で測ります。パネル自体の描画も数えるためです。

**Enter** で再集計、**Esc** で購読を止めて入力欄に戻ります。

[検索と配置式](../reference/wmc.md) · [キー早見表](../reference/keys.md) · [統計の読み方](../development/performance.md)
