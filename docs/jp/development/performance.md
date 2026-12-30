# 描画統計の読み方と比較方法

[English](../../en/development/performance.md) · [目次](../index.md)

[WMC](../controls/wmc.md) で `info stats` を開くと、最初に累計、以降は約1秒ごとの区間が表示されます。ほかの画面を測るには `info stats viewport:` の後で Tab を押します。静止時の測定は別の画面から行います。

| 値 | 数え方 | 読み違えやすい点 |
|---|---|---|
| FPS | 合成完了数 ÷ 実際の秒数 | 取得用の合成も含む。静止時の 0 は正常 |
| Host time per frame | 配置、描画リスト、記録、提出の平均経過時間 | スレッドの待ち時間を含む |
| GPU | タイムスタンプを得たフレームの平均・p95 | 欠測は集計から除外。`—` は未計測 |
| Redrawn | 再描画面積 ÷ 提出時の画面面積をフレームごとに平均 | 命令数は平均、再利用回数・転送量は区間合計 |
| Viewport totals | 作成後の提出・完了・物理表示・破棄 | 完了してから表示を取り消せば完了と破棄の両方に入る |

物理表示は PageFlip で確定します。遠隔端末に表示された時刻はここから分かりません。`--stats` は統計のためだけに描画しないので、停止中の値は古いままです。`--stats-csv FILE` は新規ファイルを指定し、Viewport ID と Frame ID の組で追います。

## 変更前後を比べる

```sh
./test.sh bench --list
./test.sh bench idle damage-dense --loops 15 --save target/before
# Switch to the candidate revision.
./test.sh bench idle damage-dense --loops 15 --compare target/before
```

同じ GPU、ドライバー、画質、Hz と計測条件を使い、試行中は実装を固定します。順番を入れ替え、欠測と失敗を残します。`warmup` 後の `test` 区間を `interval.json` と `trace.csv` で照合します。`cpu_ns` は Axial 全スレッドの CPU 時間です。更新回数が違うときは1更新あたりも比較します。

`--energy nvidia:0` で電力量を別に測れます。複数の計測器が同じ消費を含む場合があるので合算しません。[テスト API](testing.md) · [提出と表示](frames.md) · [計測事例](experiments.md)
