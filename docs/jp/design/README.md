# コアと Runtime の分担

[設計の目次](../architecture.md) · [WM の API](../wm.md#wm-と-core-の境界) · [部分合成](../rendering.md#部分合成) · [描画と通知](../frames.md)

[axial-core](../../../crates/axial-core/src/lib.rs) は座標、入力イベント、描画要素、差分と描画順の判断を扱う。寸法、画像の変更履歴、シェーダーの特性は呼び出し側から受け取る。WM、WL、Renderer はそれぞれコアの型と計算を使い、本体の [Runtime](../../../src/runtime.rs) が三者を接続する。コア単体での差分の検証には Wayland や GPU を必要としない。

## 操作を受け取ってから描画するまで

1. [Control v1 の接続](../../../src/runtime/control/socket.rs)では行の長さと構文を検査し、型付きの要求をイベントループに渡す。切断は操作と区別して伝える。[実行時](../../../src/runtime/control.rs)に接続の Seat とロック状態を確認し、対象を指定した操作ではその ID と公開世代も照合する。受信後に対象が変わり得るため、同名の Viewport が残っていても世代が違えば操作を拒否する。
2. [Desktop](../../../src/desktop.rs) が Window ID と Surface の対応を管理する。[WM](../../../crates/axial-wm/src/api.rs) は呼び出し中だけ Desktop を参照し、配置を更新する。Runtime は WM の要求を順に実行し、再描画の理由は出力ごとにまとめる。
3. [描画需要の判定](../../../src/runtime/demand.rs)では合成履歴を進めない。[出力ごとの時計](../../../src/runtime/schedule.rs)が優先度と提出目標から合成区間を予約する。実行する先頭の 1 件だけ、その時点の Layout と確定済みの SurfaceTree から [DrawList](../../../src/draw.rs) を作る。過去の DrawList を出力ごとにキューに積まない。
4. [Renderer](../../../crates/axial-renderer/src/frame.rs) が合成の変更を求める。Runtime は同じ変更を描画と画面取得に渡し、[描画命令を記録または再利用](../rendering.md#command-reuse)して直ちに提出する。GPU 完了と物理画面への表示完了は別々に処理する。
5. [Frame Callback](../frames.md#client-の通知時刻) は提出済み、または画像が変わらなかった Surface の通知可能な要求だけを扱う。通知時刻の配置は合成予定を読み取る。出力の予約も差分の世代も変更しない。

[RD](../remote-desktop.md) と [MCP](../axial-mcp.md) は [axial-desktop](../../../crates/axial-desktop/src/lib.rs) を通して Viewport の取得と Seat への入力を行う。RD のサーバーとクライアントで共有する通信形式と映像処理は [axial-rd](../../../crates/axial-rd/src/lib.rs) に置く。

## 差分の基準を誰が進めるか

[Composition::update](../../../crates/axial-core/src/damage.rs) は画像を評価中だけ借りる。返す `Changes` は合成元を参照し、画像型に依存しない。描画先と取得セッションは、それぞれ最後に反映できた世代を `changes.damage(previous)` に渡す。

| 所有者 | 記録するもの | 更新の時点 |
|---|---|---|
| Surface の画像 | 画像世代と変更画素の矩形 | 新しい内容を保持できたとき |
| Viewport または単独取得の Window | 配置と、内容・カーソル別の合成履歴 | 合成を評価したとき |
| GPU の描画先 | その画像に反映した合成世代と診断表示 | 対応する提出が完了したとき |
| 物理出力 | 表示中の画像 | 対応する PageFlip が届いたとき |
| [取得セッション](../../../crates/axial-wl/src/wayland/screencopy.rs) | 最後に受け取れた合成世代 | 取得成功の通知時 |

例えば画像 A が世代 5、表示中の B が世代 6、取得先が世代 4 で、現在の合成が世代 7 なら、A には 6 と 7、取得先には 5 から 7 の変更が要る。A の更新後に取得だけが失敗すると、次回は A の世代 7 と取得先の世代 4 からそれぞれ差分を計算する。取得元の変更や履歴切れで世代を照合できないときは全域を更新する。
