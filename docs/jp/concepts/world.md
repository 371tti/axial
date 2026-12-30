# World・Viewport・Seat の関係

[目次](../index.md)

**World** は全ウィンドウが並ぶ一つの平面です。複数のモニターやリモート接続から同じウィンドウを操作できます。

```text
World     [ Editor ]  [ Terminal ]  [ Video ]
          └──── Viewport A ──────┘
                      └──── Viewport B ─────┘

Seat A → Viewport A → Output
Seat B → Viewport B → RD
```

| 要素 | 役割 |
|---|---|
| Viewport（カメラ） | 画面に映る位置と倍率を決めます。A を動かしても B の表示は変わりません。 |
| Window | 位置・大きさ・重なり順を共有します。Terminal を動かすと A と B の両方に反映されます。 |
| Seat | ポインターとキーボードフォーカスを管理します。2 人が同じ Viewport を別々に操作できます。 |
| Output | モニターに映像を出力します。RD や MCP の仮想 Viewport にモニターは不要です。 |

**別の Viewport も同じユーザーの作業空間です。** 閲覧だけを許す場合は [RD](../integrations/rd.md) や [MCP](../integrations/mcp.md) で読み取り専用を選びます。

## Grid と座標

World の原点から右が +X、上が +Y です。左や下にも置けます。既定の 1 マスは 120 × 135 px です。1920 × 1080 の画面なら 16 列 × 8 行です。割り切れない余りは両側に分けます。

![Design と Editor の枠、Iris と Atlas のポインター](../../assets/screenshots/mcp-cursors.png)

**Mod** を押すと他の Viewport の名前と枠が見えます。カーソル名は操作中の Seat です。共有キーボードの行き先は **Mod + F6** で切り替えます。アプリが一人分しか入力を受け取れない場合は [WMC の `info`](../controls/wmc.md) で入力の所有者を確認できます。

[機器を割り当てる](../configuration/input.md) · [出力を並べる](../configuration/displays.md) · [ウィンドウの移動](../controls/windows.md) · [2人で同じ画面を操作する実験](../development/testing.md)
