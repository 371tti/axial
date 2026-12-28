# 描画スケジュールと表示時刻

[English](../en/frames.md)

[設計の目次](architecture.md) · [GPU 同期](buffers.md) · [出力と画面取得](outputs.md) · [Wayland](wayland.md)

## 描画需要とイベントループ

物理出力ごとに Surface・WM・Cursor の変更、可視アニメーションの継続、画面取得要求から描画需要を判断する。外部バッファへの描画は取得要求があるときだけ行う。[Runtime](../../src/runtime.rs) は表示と外部取得の双方に需要がある場合に交互に選ぶ。物理出力は前回の次から順に描画できるものを探す。外部取得では単独 Window と Viewport を交互に選び、Viewport 間も輪番にする。GPU への提出はコンポジタ全体で同時に 1 件までとする。PageFlip の完了待ちは対象の物理出力に限る。

変更が表示に影響する Viewport だけを再描画の対象とする。描画可能になった時点で最新状態から Layout と DrawList を生成する。描画の要否の判定では合成履歴を進めない。交互に使う描画先も同じ取得元の[部分合成](rendering.md#部分合成)の履歴を参照する。各描画先は GPU 完了時に反映済みの世代を記録し、次回はその世代以降の変更をまとめて反映する。

WM は配置や重なり順の変更を操作ごとに一つの再描画要求にまとめる。Wayland 側は出力ごとに最後に提出した通常表示とサムネイルの Surface 一覧を保持する。差分判定、Frame Callback の配分、出力への出入りの通知はこの一覧を共用する。個別 Window の取得では出力の一覧を変更しない。

Wayland は同期した子 Surface の変更を親とともに確定し、画素・外観・形状・入力領域を区別する。通知だけの Commit はロールを検証し、描画データを作らずに処理する。入力と描画は同じ Layout で確定した Window の寸法を使う。画素だけが変わり、配置もポインターも静止していれば、入力先を調べ直さない。

Mod 中に表示する他の Viewport の枠と名前タブ、そこに属する Seat のカーソルと名前タグは、表示側と相手側のカメラを同じ描画時刻で評価して投影する。相手のポインターが移動した場合は、相手の画面内の座標を 80 ms の cubic ease-out で補間してから投影する。すぐに追従し、終点で減速する。途中の更新ではその時点の表示位置から補間をやり直す。同じ Viewport 内のカーソル表示と入力判定には実際の座標を使い、補間による入力イベントは生成しない。

- Submit 成功時に今回の需要を消費する。`layout.next_frame` が true の場合や、他の Viewport の枠またはカーソルの移動が画面に影響する間は、次回の需要を維持する。
- Submit 後の状態変更は Dirty を再設定する。
- Submit / KMS Commit の失敗時は再描画需要を失わない。再試行には有限の間隔・回数を設ける。
- Surface 更新だけがあり、通常表示とサムネイルの対象が変わらない場合、遮蔽判定後の合成結果を現在表示中の画像と比較する。同じ世代なら GPU 提出と PageFlip を省き、Frame Callback はアイドル時の規則で通知する。物理出力では表示中のバッファ、ヘッドレスではその出力の描画先を参照する。
- 画面取得、Presentation Feedback の要求、ロック、アニメーション、`debug damage` の表示や消去には通常の提出経路を使う。
- 表示内容が変わらず Frame Callback だけが残る場合は、最後の通知から出力の更新間隔（サムネイルではその制限も適用）を空け、GPU 提出や PageFlip を行わずに通知する。複数の物理画面に映る場合は最も短い更新間隔を使う。実際の描画や表示完了を待つ間はその経路を優先する。通知だけで Presentation Feedback の成功や Buffer Release を返さない。
- 非表示 Surface の Callback だけで描画を継続しない。

```text
EventLoop
    → Dispatch Wayland / Input / DRM / Timer
    → Reflect Committed State
    → Update WM / Apply Actions
    → Process GPU Completion / Presentation
    → Render If Possible
    → Wait For Events
```

GPU Completion と PageFlip は別の Event とする。物理出力では PageFlip を継続描画の進行基準とし、独立した FrameClock・Deadline Prediction・Slack Scheduling は導入しない。

状態変更を処理する区間と描画を開始する区間を分離する。イベントの連続供給によって描画が永久に延期されないよう、Dispatch の処理量を制限する。

描画需要も未完了の実行もない場合は EventLoop を休止させ、GPU を実行しない。

## Frame Callback

Frame Callback は次の描画内容の供給を促すための通知であり、Buffer Release や Presentation Feedback と同一視しない。

ズームアウトで等倍枠（`Viewport.rect`）の外にだけ見える Window を **サムネイル（thumbnail）** と呼ぶ。実画面と取得中の仮想画面を通して次の表を上から順に適用する。取得要求のない仮想画面は判定に含めない。

ただし仮想画面でポインターを動かしたときは、取得の合間でも移動先の Surface に限り、待機中の Frame Callback を一度進める。通知までに同じ Seat の移動が重なれば最後の移動先にまとめる。通常の更新間隔とサムネイルの上限を守り、表示や取得に伴う通知を優先する。入力だけで画像取得や継続的な描画を開始しない。

| Window が映る領域 | 通知頻度 |
|---|---|
| いずれかの等倍枠に一部でも映る | 通常 |
| サムネイルでのみ映る | `thumbnail_fps` で制限 |
| どこにも映らない | 通知を保留 |

`thumbnail_fps` が正数なら各 Surface への通知を毎秒その回数までに制限し、`0` なら通知を保留する。`null` ではサムネイルにも通常頻度で通知する。

パンに伴って等倍の枠も移動する。枠内に入った Window はすぐに通常の通知頻度に戻す。間引くのは可視 Surface の `wl_surface.frame` の完了通知（`wl_callback.done`）で、未通知の要求は次に通知可能になるまで保持する。要求がなければ定期的に起床しない。

Viewport の合成 FPS にズームによる上限を設けない。カメラ操作やカーソルは通常どおり更新し、クライアントが独自に Commit した内容も通常どおり合成する。

### 通知するフレームの選択

更新頻度を決めた後、同じ Callback を複数回送らないように通知元を一つ選ぶ。描画を伴う場合、物理出力は PageFlip 成功、ヘッドレスと仮想 Viewport は描画完了を通知の基準とする。

- 同一 Surface が物理画面と仮想画面に重なる場合、同じ更新を表示する物理画面の通知を優先する。仮想画面の取得だけで物理画面向けの Callback を消費しない。
- 物理画面同士の重複では、対象 Commit を描画する最初の Submission が Callback を取得する。他の画面は同じ Callback を再送せず、個別に GPU 利用参照を保持する。
- GPU 完了待ちと PageFlip 待ちの期限・Callback を分ける。物理画面の読み戻しが表示完了を待つ間は、同じ取得要求の管理領域を使う仮想キャプチャを延期する。
- Submission の対象となる可視 Surface のうち、通知可能な Surface の確定済み Callback を WL がまとめて取得し、対応する表示結果まで保持する。
- 表示成功時は該当 Callback を一度だけ通知し、提出後に確定した Callback は次回以降に処理する。
- 表示失敗時は未通知 Callback を次回の処理対象に戻す。破棄済み Surface 等の Callback は Protocol に従って処理する。
- 非表示 Surface の Callback は抑制し、再表示時に処理を再開する。
- Frame Callback の対象は表示範囲との交差で決める。他の Window による完全遮蔽はこの判定に含めない。

Buffer Release は Client Memory の利用終了に基づいて独立に処理する。

## Presentation Feedback

[presentation-time](https://wayland.app/protocols/presentation-time) の各 Feedback 要求を対象 Surface の次の Commit に結び付ける。対応する更新の表示が確定したら `presented`、表示されずに置き換えられた場合や表示前に Surface が破棄された場合は `discarded` で一度だけ完了する。

物理出力では実際に更新を含む PageFlip の時刻を `clock_id` と整合する精度で保持する。複数出力に同じ更新が映る場合も、通知の基準は一つの出力に絞る。GPU 完了やキャプチャへのコピー完了を物理画面への表示として通知しない。統計表示を無効にしても通知は行う。

ヘッドレスの通常出力は GPU 完了を処理した時刻で通知する。`presentation-time` v2 には可変更新の最短周期としてモード周期を伝える。165 Hz なら 6,060,606 ns になる。v1 は 0 を受け取る。要求時だけ描く仮想 Viewport の取得には周期がないため、どちらの版でも 0 を返す。どちらも物理表示のフラグを立てず、単なる読み戻しで同じ更新を再通知しない。

## Viewport ごとの描画計測

Viewport ID と Frame ID で描画要求・GPU 提出・完了・表示を対応付ける。異なる出力の結果は混ぜない。計測できない値は `N/A` とする。

| 項目 | 計測内容 |
|---|---|
| 描画 FPS・件数 | 単位時間内の合成完了数。提出・GPU 完了・表示・破棄の件数を分ける |
| CPU | Layout・DrawList 構築と描画コマンド記録にかかった時間 |
| GPU | Vulkan Timestamp Query で測った合成時間。GPU 完了後に回収し、計測のために待機しない |
| 表示 | 同じ出力の PageFlip 時刻の差と、同一時計で測った GPU 提出から PageFlip までの時間 |
| 再描画理由 | Surface 更新、WM 操作、カーソル、アニメーション、Frame Callback、キャプチャなど。統合された要求の理由も残す |

物理出力の表示時刻には [Presentation Feedback](#presentation-feedback) と同じ PageFlip イベントを使う。取得専用フレームは物理表示の集計から除く。仮想出力の合成完了とリモート端末での表示は別の計測点とする。

オンスクリーン表示には対象 Viewport の解像度・リフレッシュレートと上記の統計を載せる。通常の描画時に直近の確定値を表示し、数値の更新だけで再描画やタイマー起床を要求しない。静止中は最後の表示値が残るため、無描画の確認には提出件数の差を使う。
