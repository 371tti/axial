# 画面の配置、GPU、描画の同期

[English](../../en/configuration/displays.md) · [目次](../index.md)

[設定画面](settings.md)の **Graphics** では、マウスがどの画面へ渡るかと、各画面が [World](../concepts/world.md) のどこを映すかを別々に指定します。

| 目的 | ページ | 座標 | 反映 |
|---|---|---|---|
| 実物の並びに合わせる | Arrange displays | 各画面の左上。右・下が正 | 試用後に保存 |
| 最初に映す位置を決める | GPU and startup → World origin | 各 Viewport の左下。右・上が正 | 次回起動 |

## 配置と回転

1. **Arrange displays** で画面を選んで時計回りの角度を指定します。ドラッグで隣の辺に吸着し、**Row** と **Column** で一列に整列できます。
2. **X** と **Y** を px 単位で調整します。重なりをなくし、辺を通って全画面を行き来できるようにします。角だけの接触では通れません。
3. **Apply** を押し、共有する辺をポインターが通れるか確認します。15 秒以内に **Keep changes** を押さなければ元に戻ります。抜き差しや別ツールで配置が変わったら **Refresh** します。

配置は出力名ごとに `$XDG_STATE_HOME/axial/outputs.json`（通常 `~/.local/state/axial/outputs.json`）に保存します。初期化するには Axial 終了後にこのファイルを退避します。再接続時は保存した配置を復元します。[画面共有](../integrations/sharing.md)は回転や再接続後に選び直します。

外部ツールでも位置と回転を変えられます。次は 4K の画面を縦にして左に置く例です。出力名は 1 行目の結果に合わせます。全画面を有効、倍率を 1、解像度と Hz を現在値に保ちます。未対応の変更を含むと全体が拒否されます。

```sh
wlr-randr
wlr-randr --output DP-6-Viewport --transform 270 --pos -2160,0
```

## GPU と起動時の出力

**GPU and startup** の **Automatic** は GPU 間の転送が少ない経路を優先します。固定する場合は `axial --list-gpus` で描画候補、端子と Hz を確認します。画面で GPU を選ぶと、利用できれば `/dev/dri/by-path/` のパスを保存します。表示先のカードは別途選べます。[複数カードでの制約](../development/outputs.md)も確認してください。

外部モニターを外して使う場合は **Physical displays → Automatic** を選びます。自動検出では起動時に開いたカード上の新しい画面も使えます。端子を固定する場合は **Customize → Add** で追加し、**Make primary** で主画面を選び、推奨解像度の Hz と World 原点を指定します。両画面に同じ場所を映すには原点をそろえます。

```yaml
outputs:
  - {connector: card1-eDP-1, hz: 60}
  - {connector: card2-DP-1, hz: 120, origin: [1920, 0]}
```

**指定 GPU、端子、Hz が使えない場合は起動できません。** 自動選択に戻すには `gpu` を削除し `outputs: []` とします。複数カードに同名の端子があればカード名を付けます。再接続時に指定 Hz が使えない端子は停止したままです。[起動引数](../reference/cli.md)の `--output`、`--secondary`、`--hz` のどれかを使うと、その回は保存した出力一覧全体を置き換えます。

**Initial rotation** は保存済みの配置がない画面に効きます。**Subpixel layout** は回転前の物理配列が分かる画面だけ変更します。回転は別に通知し、文字の描画はアプリが決めます。

## 描画の同期

**Graphics → Scheduling** で **Apply** を押すまで図だけが変わります。図は左から右へ時間が進み、縦線が通知、横棒が応答時間の見積もり、右端が画像の選択時刻です。実測値は表示しません。

![フレーム通知のタイミング](../../assets/screenshots/scheduling.png)

- **Immediate** は通知可能になり次第送信します。比較用の **Spread**（優先度順に間隔を空ける）、**Batch**（一斉通知）、**Hybrid**（間隔を順に半減）は削除予定です。
- **Displays** は YAML で選んで起動した端子だけ試用できます。同期優先度が高い画面から合成時間を確保します。周期を空欄にすると画面の Hz に従います。**Frame margin** は各見積もりに加算されます。
- **Applications → Add app** で Wayland のアプリ ID か X11 クラス名を指定します。例えば `client_sync: {org.example.Player: {sync_period_us: 33333}}` は同じ Surface への通知を約 30 回/秒に抑えます。物理画面の Hz は変わりません。

**Keep changes** で保存します。試用中に設定が再読み込みされると試用は終了します。別ファイルの編集時は **Save file** でそのファイルだけを更新します。[同期キー](../reference/config.md#client_sync) · [通知時刻の計算](../development/frames.md)
