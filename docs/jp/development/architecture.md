# 状態の所有者と実行順序

[English](../../en/development/architecture.md) · [目次](../index.md)

[Runtime](../../../src/runtime.rs) のイベントループが [World](../concepts/world.md) の論理状態を直列に更新する。入力待ち、GPU 完了待ち、物理出力の表示待ちは別々に進む。操作を追加するときは、まずどの状態を変更するか、その変更をいつ確定できるかを決める。

## コードの境界

| 担当 | 所有する状態と判断 |
|---|---|
| [axial-core](../../../crates/axial-core/src/lib.rs) | 座標、入力、描画要素の値型と可視領域・差分の計算。Wayland オブジェクトや GPU ハンドルを持ち込まない。 |
| [axial-wl](wayland.md) | Smithay の Surface ツリー、ロール、Seat、フォーカス、Grab、シリアル、出力の公開と DRM/KMS の利用状態。 |
| [axial-wm](wm.md) | Window の矩形・順序、Viewport のカメラ、操作とアニメーション。フォーカス先を提案し、実際の配送は WL に委ねる。 |
| [Desktop](../../../src/desktop.rs), Runtime | Window ID と Surface、Surface と現在の Texture の対応。描画需要と提出・表示の対応。 |
| [axial-renderer](rendering.md) | Texture、パイプライン、描画先、GPU に提出済みの資源。WL と直接やり取りしない。 |

[Control](../api/control.md) の操作を例に、同じ名前の Viewport が作り直される場合を考える。

1. [ソケット](../../../src/runtime/control/socket.rs)で行長と構文を検査する。イベントループが受け取るのは型付きの要求と応答先。切断は独立したイベントにする。
2. [実行時](../../../src/runtime/control.rs)に Seat の割り当て、ロック、対象 ID と公開世代を照合する。受信後に世代が変わっていたら、同名でも新しい対象への操作を拒否する。
3. WM が呼び出し中だけ Desktop を参照し、状態を更新する。Runtime は返された操作を順に実行し、再描画理由を出力別にまとめる。
4. [描画可能な仕事](frames.md)を一つ選び、最新の配置と確定済み Surface から描画リストを作る。[提出した資源](buffers.md)は GPU 完了まで、[表示用画像](outputs.md)は KMS の利用終了まで保持する。

[WMC](../reference/wmc.md) は `axial-management` のコマンド定義を解析・補完・配置計算で共有する。別プロセスの [RD](../api/rd.md) と [MCP](../api/mcp.md) は `axial-desktop` を通して同じ取得・入力経路を使う。通信形式と映像処理は `axial-rd` に閉じる。

## 設定の試用と反映

[再読み込み](../../../src/runtime/live.rs)は保存・置換・SIGHUP をまとめ、全 Seat のキーとボタンが離れてから反映する。起動時の上書きを含め全体を検証し、準備が失敗したら従来値を保つ。比較の基準を進めるのは適用した項目だけ。例えば `theme` と `grid` を同時に保存しても、再保存で `grid` の再起動待ちは消えない。[項目別の反映時期](../reference/config.md)を参照。

[設定用接続](../../../crates/axial-wl/src/wayland/preview.rs)は設定ファイルを指定したセッションで起動時に確認した `axial-ui` に限定する。

- v1 の試用はセッションに 1 件。元の出力配置は WL、同期設定は Runtime が保持する。開始した接続だけが 15 秒以内に確定できる。期限切れ・取消・切断・ロック・出力構成変更で復元する。確認待ちの値は自動保存から外し、確認後に検証・置換して読み直す。
- v2 は仮想 Seat の通知とキー記録を追加。直前の操作とフォーカスが設定画面に一致した Seat だけが対象。v3 の `started` は 10 秒の期限、`recording_key` は途中表示、`recorded` だけが確定値。

[GlobalShortcuts](../../../src/runtime/portal.rs) の登録は専用バスの Portal の現在の所有者から受け、許可と設定反映を待って返す。配信先は押下時に固定し、複数 Seat が同じ操作を押していれば最後の解放で終了を知らせる。

## 動作範囲

本体は描画 GPU と Graphics Queue を一つずつ使い、すべての画面とカーソルを合成する。Direct Scanout、ハードウェア Overlay・Cursor、HDR・ICC 色管理、デバイス喪失後の自動復旧は対象外。別プロセスの RD は独自の映像用デバイスと Queue を使う。[Wayland の対応範囲](../api/wayland.md)と [X11 の制約](xwayland.md)も参照。

## セッションの境界

[ログイン用 Runtime](../../../src/runtime/greeter.rs) は UI と RD の子プロセスを所有する。最初の物理キーやボタンを渡す前に配信を止め、VT 休止で待機中の入力権限も失効させる。UI 異常終了時も提出済みの処理を待ち、RD と KMS を解放する。greetd が別プロセスで開始する利用者セッションへ World・Seat・接続・設定を引き継がない。
