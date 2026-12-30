# 既定キー

[English](../../en/reference/keys.md) · [目次](../index.md)

`Mod` は左右の Super。変更は [Settings → Shortcuts](../configuration/input.md)、定義は [config.yaml](../../../config.yaml) の `shortcuts` です。

| 押し続けるキー | 矢印 | マウス移動 |
|---|---|---|
| Mod | 1マス移動 | カメラを動かす |
| Mod + Shift | 次の境界まで移動 | — |
| Mod + Ctrl | 窓と一緒に移動 | 窓と一緒に移動 |
| Mod + Ctrl + Shift | [Swap](../controls/swap.md) | — |
| Mod + Alt | 1マス伸縮 | マス単位で伸縮 |
| Mod + Alt + Shift | 次の境界まで伸縮 | — |
| Mod + Ctrl + Alt | 方向で選択 | 移動と伸縮 |
| Mod + Ctrl + Alt + Shift | 完全に隠れた窓を飛ばして選択 | — |

| キー | 動作 |
|---|---|
| Mod + ホイール、Mod + PageUp / Mod + PageDown | 中央を拡大 / 縮小。Mod を離すと等倍 |
| Mod + 0 | 原点、等倍 |
| Mod + Enter / Home + Enter | Alacritty / `terminal`（Konsole） |
| Mod + F | グリッドいっぱいにリサイズ |
| Mod + H / Mod + Tab | 最小化 / 復元 |
| Mod + Q | 終了要求。[長押しで強制終了](../controls/windows.md) |
| Mod + /、Mod + M、Mod + C | [WMC](../controls/wmc.md) を空欄、`move `、`call ` で開く |
| Mod + F6 | 共有キーボードを次の Seat へ |
| PrintScreen | [PNG 保存](../integrations/sharing.md)（grim） |
| Ctrl + Alt + F1〜F12 | 物理キーボードから VT 切り替え |
| Ctrl + Alt + Esc | 手元ではログアウト。RD クライアントでは接続を保って手元に戻る |

## パレット内

| キー | 動作 |
|---|---|
| Tab / Shift + Tab | 次 / 前を補完 |
| ↓ / ↑ | 候補を選択。空欄の ↑ は履歴へ |
| Enter | 選択中なら補完、通常は確定、詳細表示なら更新 |
| Esc | 選択解除、詳細から戻る、未確定のまま閉じる |
| Ctrl + P / Ctrl + N | 古い / 新しい履歴。最新の次は下書き |
| Ctrl + A、C、X、V、Z、Y | 全選択、コピー、切り取り、貼り付け、元に戻す、やり直す |
| Ctrl + ← → / Shift + ← → | 単語移動 / 範囲選択 |
| Home / End | 行頭 / 行末 |

パレット内の割り当ては [wmc.yaml](../../../wmc.yaml) で変更します。
