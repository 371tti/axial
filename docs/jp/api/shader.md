# Shader API

[目次](../index.md)

[枠やグリッドに指定する](../configuration/shaders.md)各 Slang ファイルで `float4 decorate(Decoration d)` を定義します。Axial が `Decoration` とフラグメントのエントリーポイントを提供します。次は外側 1 px を残し、フォーカス時に内側の 1 px を濃くする例です。

```slang
float4 decorate(Decoration d) {
    float edge = d.edgeDistance();
    if (edge >= 2.0) return 0.0;
    float opacity = edge < 1.0 ? 1.0 : lerp(0.4, 1.0, d.amount);
    return d.color * opacity;
}
```

戻り値は**リニア RGB、乗算済みアルファ**の RGBA です。枠も矩形全体を描くため、中央を透かす部分では `0.0` を返します。透明度を変えるときは上の例のように 4 成分すべてに係数を掛けます。輪郭の外は Axial が切り取ります。

## 適用箇所

| `shaders` | 対象と例外 |
|---|---|
| `window_border` | フォーカスの有無にかかわらず同じ関数を使います。全画面・最小化中は枠を描きません。非フォーカス枠が無効なら、フォーカスを失う遷移の終了後に描画を省きます。 |
| `viewport_border` | 縮小中の自分の等倍枠と、他の Viewport の枠 |
| `grid` | ガイド表示中の背景を描きます。`grid_opacity` が 0 なら呼ばれません。 |

## Decoration

座標は出力回転前の画面 px です。左上を原点に右と下が正で、`origin + pixel` は Viewport 内の描画位置です。

| 型と名前 | 意味 |
|---|---|
| `float2 pixel`, `size` | 矩形左上からの位置、矩形の幅と高さ |
| `float2 uv` | 矩形内の相対位置です。`pixel = uv * size` の関係が成り立ちます。 |
| `float2 origin`, `viewportSize` | 矩形左上の座標、Viewport 全体の幅と高さ |
| `float radius` | 最寄りの角の半径です。0.25 px 刻みで指定し、短辺の半分が上限です。直角は 0 です。 |
| `float edgeDistance()` | 角丸を含む輪郭までの符号付き距離です。内側が正です。 |
| `float2 phase`, `pitch` | グリッド専用の位置補正と間隔です。`pixel + phase` が格子の座標になります。 |
| `float4 baseColor`, `activeColor` | 非フォーカス色とフォーカス色です。ガイドでは透明と表示色に対応します。どちらもアルファを乗算済みです。 |
| `float4 color` | `lerp(baseColor, activeColor, amount)` |
| `bool active` | 遷移の目標がフォーカスあり、またはガイド表示なら真です。 |
| `float progress` | フォーカスまたはガイドの遷移の経過割合です。どちらの向きでも 0 から 1 に進みます。 |
| `float amount` | 補間曲線を適用した強さ（0〜1）です。途中で反転すると現在値から続きます。 |
| `float motionProgress` | ウィンドウの移動、サイズや表示の変化の経過割合です。フォーカスとは独立しています。 |

`progress` と `motionProgress` は [`animation.duration_ms`](../reference/config.md#animation) を基準にし、終了後と時間 0 のときは 1 です。独立した時計や連続再描画の要求はありません。[focus.slang](../../../examples/shaders/focus.slang) では `t * (1 - t)` で動作中だけ枠を薄くします。

## インターフェイスの検証

`slangc` で Axial のコードと一緒に SPIR-V にコンパイルし、ステージ、エントリー、入出力、リソースの配置を検証します。独自のバインディングは追加できません。この検証は任意のシェーダーの安全性を保証しません。[描画の実装](../development/rendering.md) · [API の互換性](overview.md)
