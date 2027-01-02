# コンポジタのアーキテクチャ

[目次](../index.md)

Axial では、一つのセッションで全 Seat が同じ [World](../concepts/world.md) を操作します。[Runtime](../../../src/runtime.rs) のイベントループが操作を順に適用し、出力ごとに必要な描画を予約します。配置の変更、アプリによる画像の更新、物理画面での表示はそれぞれ別の時点で確定します。

## コードの境界

[本体の依存関係](../../../Cargo.toml)のうち、矢印は通常ビルドで直接利用する内部クレートを指します。`axial-` は本体以外の名前から省略しています。

```text
axial    -> wl, wm, renderer, config, core, management
wl       -> core, management
wm       -> core, management, config
renderer -> core
config   -> management
```

`core` には座標・入力・描画要素の値型と可視領域の計算を、`management` には管理コマンドと配置計画を置きます。WL・WM・Renderer は互いに依存しません。例えば WM はフォーカス先を Window ID で返します。Runtime がその ID を現在の Surface に対応付けるため、WM に Wayland オブジェクトの寿命を追跡する処理は要りません。

| 状態の所有者 | 確定する状態 |
|---|---|
| [WL](wayland.md) | Surface ツリーに適用済みの内容、Seat ごとのフォーカス・Grab・シリアル、ロックの所有者 |
| [WM](wm.md) | Window の目標矩形と重なり順、Viewport ごとのカメラ、操作とアニメーションの進行状況 |
| [Desktop](../../../src/desktop.rs) | Window ID と Toplevel、Surface と現在の Texture、出力と Viewport の対応 |
| Runtime | 入力の配送経路、出力ごとの描画需要、提出したフレームと表示・取得要求の対応 |
| [Renderer](rendering.md) | Vulkan の描画先・パイプライン・提出済みの処理が参照する資源 |

## イベントとキュー

[イベントループ](../../../src/runtime.rs)は `calloop` で入力・接続・完了通知と次の期限を待ちます。起床後はセッションやロックの変化を反映してから、前回までの表示と GPU 処理の完了を扱います。次に出力と設定を更新し、実行できる[描画](frames.md)を一つ選んでクライアントへの送信を進めます。

| 経路 | 順序を守る理由 |
|---|---|
| [Wayland と Xwayland](../../../src/runtime/wayland.rs) | `WlEvent` を取り出して Desktop に反映し、その間に追加された破棄も処理してから WM に通知します。同期した親子の片方だけが更新された状態や、画像の取り込み失敗で消えた窓を配置に使わずに済みます。 |
| [Control](../../../src/runtime/control/socket.rs) | 接続ごとに構文を検査し、型付きの要求と応答先をキューに入れ、応答を待ちます。[実行時](../../../src/runtime/control.rs)に対象指定付きの入力要求を Seat の割り当て・Viewport ID・公開世代と照合し、ロック中は拒否します。待つ間に同名の Viewport が作り直されても、古い入力は届きません。 |
| [GPU 完了](../../../crates/axial-renderer/src/completion.rs) | 専用スレッドがフェンスを待ち、結果をキューに入れてからループを起こします。期限に達した場合も結果を確認するため、起床通知の処理が遅れても完了を見落としません。 |

### ウィンドウのリサイズ

1. WM は [`DesktopView`](../../../crates/axial-wm/src/api.rs) を呼び出し中だけ借り、サイズ制約を参照して目標矩形を更新します。`WmResponse` で入力の扱い、順序付きの操作、再描画の要否を返します。
2. Runtime は `Configure` などの操作を順に実行します。連続した操作の再描画はまとめられます。アプリが `ack_configure` を返しても、まだ新しい画像は届いていないため、更新した枠には前の画像を使います。
3. 新しいバッファを含む commit が適用されると Desktop が画像を差し替えます。次の描画ではその時点の枠と画像を組み合わせます。提出済みの描画が参照する[古い画像](buffers.md)は GPU 完了まで残ります。

## 物理出力と画面取得の確定

[Desktop](../../../src/desktop.rs) は Viewport の登録時に、取得元を物理出力の番号か仮想 Viewport の ID に決めます。[画面取得](../../../crates/axial-wl/src/wayland/screencopy.rs)では接続の権限と要求を取得元の公開世代に結び付け、再公開後に古い要求が新しい画像を受け取るのを防ぎます。セッションだけを閉じても、残ったフレームは引き続き変更通知を受け取れます。

[物理出力と画面取得](../../../src/runtime/presentation.rs)を同時に処理する場合も、GPU への提出は全体で同時に 1 件、PageFlip 待ちは出力ごとに 1 件です。A の表示を待つ間に B の描画を始められます。

```text
GPU submission        fence          KMS commit          PageFlip
    |------------------>|--------------->|------------------>|
    |   GPU in flight   |                |  flip pending     |
    |                                    |                   +-> presented + capture
    +-> revoked -> discard at fence       +-> revoked -> retire flip only
```

例えば KMS への提出後、PageFlip の前にロックがかかると、Runtime はそのフレームの表示通知と取得結果を取り消します。`Flip` から `Presentation` を外し、`Flip` 自体は残します。すぐにロックを解除しても古い結果は復活しません。ここで `Flip` まで消すと、[KMS](outputs.md) がまだ読み出している画像を上書きしかねません。

## 設定の試用と反映

起動と再読み込みは同じ[設定の検証と変換](../../../src/config.rs)を通ります。設定画面とグローバルショートカットの承認は[保存処理](../../../crates/axial-config/src/edit.rs)を共有します。読み込み後に設定値が変わった場合や、一時ファイルの検証中に元ファイルが編集された場合は、上書きせずエラーを返します。

[再読み込み](../../../src/runtime/live.rs)は全 Seat のキーとボタンが離れ、入力の配送が終わり、GPU 提出が完了するまで待ちます。押下と解放を異なる設定で処理したり、使用中のシェーダーを差し替えたりするのを防ぎます。次回の比較基準を更新するのは[反映した項目](../reference/config.md)だけです。

[設定の試用](../../../crates/axial-wl/src/wayland/preview.rs)はセッションごとに 1 件に限り、開始した接続だけが期限内に確定できます。取消・期限切れ・切断時に戻せるよう、WL が元の出力配置を、Runtime が元の描画スケジュールを保持します。出力配置の保存に失敗すれば WL が復元し、スケジュールは設定画面がファイルを置換し本体が読み直すまで試用状態を保ちます。

[キー記録](../api/protocols.md#axial-settings-v1)では、直前に設定画面を操作し、同じ Surface にキーボードフォーカスが残っている Seat を選びます。`recording_key` は表示用で、保存には `recorded` で確定した値を使います。

## 動作範囲

本体は単一の GPU とグラフィックスキューで全出力とカーソルを合成します。Direct Scanout、ハードウェア Overlay・Cursor、HDR・ICC 色管理、デバイス喪失後の自動復旧は対象外です。

## セッションの境界

[クライアントの役割](../../../src/runtime/clients.rs)は Wayland 接続時に決まります。設定画面は起動時に確認した `axial-ui` と実行ファイルのデバイス番号・inode が一致する場合に識別します。シェルからは一般のアプリも起動できるため、シェルの権限を与えるのはシェル自身と、登録済みの実行ファイルに一致する直属の子だけです。

[GlobalShortcuts](../../../src/runtime/portal.rs) の登録は専用バスの Portal の現在の所有者から受け付けます。押下時に配信先を決め、複数 Seat が同じ操作を押している間は、最後の解放まで終了を通知しません。

[RD](../api/rd.md) と [MCP](../api/mcp.md) は別プロセスで動き、`axial-desktop` を介して取得と入力を要求します。[ログイン画面](../../../src/runtime/greeter.rs)では専用の Runtime が UI と RD を起動し、最初の物理キーやボタンを届ける前に配信を止めます。greetd が開始する利用者セッションは新しい World と Seat を持ち、ログイン画面の接続や設定を引き継ぎません。

### 障害の影響範囲

| 発生箇所 | 終了条件と処理 |
|---|---|
| [Wayland 要求](../../../crates/axial-wl/src/wayland/) | プロトコル違反は要求元に通知してその接続を切ります。`new_id` を受け取って接続を継続する場合は、利用不可の IME 宛ての要求でも子を初期化します。 |
| [Xwayland](../../../crates/axial-wl/src/wayland/xwm.rs) | X11 停止時は破棄処理が参照する管理情報を接続の切断まで保持します。Wayland アプリは動作を続けます。 |
| [子プロセス](../../../src/runtime/clients.rs) | `axial -- COMMAND` の起動コマンドが終了するとセッションも終了します。後から起動したアプリの異常終了はそのプロセスに限られます。 |
| [イベントループ](../../../src/runtime.rs) | ハンドラーの最初のエラーを保持して処理を打ち切ります。イベント配送、Wayland 要求の適用、出力更新、合成、送信のどこで失敗したかを記録します。 |
| [GPU 提出](../../../src/runtime/submit.rs)・[完了と表示](../../../src/runtime/presentation.rs) | 再試行対象は 3 回目の失敗で終了します。デバイス喪失、提出後の完了監視失敗、GPU 完了や KMS ページフリップのタイムアウトでは、使用中のバッファを再利用せずに終了します。 |

[診断処理](../../../src/diagnostics.rs)はデスクトップのエラーと panic を別々に保存します。[ログの照合手順](../troubleshooting/problems.md#突然終了した)

[設計思想](principles.md) · [コードマップ](map.md)
