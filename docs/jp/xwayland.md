# XWayland の直接統合案

[English](../en/xwayland.md) · [設計の目次](architecture.md) · [現行の X11 設定](guide/settings.md#x11-アプリを使う) · [#136](../../todo.md#調査と修正)

**検討中 · `feat/native-xwm`**　現行版は [Satellite 経由](wayland.md#セッションとシェル)。この案では X サーバーに引き続きシステムの `Xwayland` を使い、X11 のウィンドウ管理（XWM）を Smithay 経由で Axial に組み込む。採否は同じ環境での比較後に決める。

## 解決したいこと

**別の Viewport から Window が見えても、アプリの解像度・位置・入力先は変わらない。** 画面を観察するだけの操作が、ゲームの全画面設定や手元のキーボードを変えてはいけない。

横 3840×2160、縦 2160×3840、MCP 1280×720 の構成では、縦画面と MCP が X11 上の同じ原点に出た。Satellite 0.8.3 のログには同じ Surface の表示寸法が横→縦→横と変わり、仮想画面と実画面が交互に主画面になる記録がある。[出力への進入](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/server/event.rs#L197-L241)から[フォーカスと主画面の設定](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/xstate/mod.rs#L1381-L1438)が呼ばれる。入力停止との因果は未確定。[一時画面の削除で Satellite が終了する問題](guide/workarounds.md#xwayland-output)は別件。

## 責務

```text
X11 app ─ Xwayland ┬─ X11Wm ───────┐
                   └─ wl_surface ──┤
Wayland app ── xdg + wl_surface ───┤
                                   ↓
                          WL   プロトコル処理
                                   ↓
                          Core WindowId + Surface ↔ WM 配置
                                   ↓
                              描画・入力判定
```

| 所有者 | 決めること |
|---|---|
| `axial-wl` | Xwayland の接続、XWM、XID と Surface の対応、X11 に公開する出力と入力機器、プロトコルへの応答 |
| `axial-core` | セッション内の WindowId、起動元 Seat の解決、マップ中の Surface と Texture、既存の描画・入力経路への接続 |
| `axial-wm` | World の目標 Rect、順序、フォーカス方針、サイズ制約、最大化・全画面・復元 |

[Desktop の Window 表](../../crates/axial-core/src/desktop.rs)は現在 `ToplevelSurface` 固定。Smithay の `desktop::WindowSurface`（Wayland / X11）を使い、タイトル、クラス、親、寸法制約、configure、activate、close の差だけを境界に置く。描画とヒットテストには関連付いた `WlSurface` を渡す。WMC、Shell、RD、MCP、Renderer に X11 用の配置やコピー処理を増やさない。

## X11 に見せる画面

Xwayland 専用の `wl_output` を一つ公開する。起動時の主画面の**設置方向を反映した等倍寸法**と Hz を採用する。Headless では起動時の出力を使う。左上 (0, 0)、Scale 1、Transform normal とし、X サーバーの生存中は固定する。対応する xdg-output も同じ配置を返す。KMS、描画先、Seat、操作可能な Viewport は追加しない。

- [出力の公開先](../../crates/axial-wl/src/wayland/screencopy.rs)で接続を区別する。Xwayland には専用出力だけを、通常のアプリ・Shell・取得接続には従来の出力だけを公開する。X11 内の Surface の出入りと、Shell に伝える各 Window の実際の可視範囲を分ける。
- カメラ移動、ズーム、出力の抜き差し、RD・MCP の開始と終了で RandR の構成や主画面を変更しない。表示先の増減から X11 の configure やフォーカス要求を生成しない。
- **制約**　X11 のモニター選択には一つしか出ない。Axial ではどの画面にも同じ Window を表示できる。別の縦横比の全画面、X11 の画面を超える寸法、画面をまたぐ絶対位置指定は採否を左右する。ゲームが必要とする寸法やポインター範囲を確保できない場合は固定方式を見直す。

例として、横 4K が主画面なら、MCP がそのゲームを 1280×720 で観察しても X11 の画面は 3840×2160 のまま。MCP が明示的に Window をリサイズした場合だけ、その Window の寸法を変更する。実画面だけを列挙する案でも抜き差しによる再配置が残り、Seat ごとに X サーバーを分ける案では実行中の同じアプリを引き継ぎにくいため、まずこの構成を比較する。

### 座標とサイズ

X11 の root は有限で左上原点。World は負の座標も持つ [上向き正の Rect](wm.md#world-と-rect)。管理対象の各 Window は X11 側の位置と World 側の位置を独立に持つ。X11 側では root の中央に置き、各軸の開始位置を `max(0, floor((root の長さ − Window の長さ) / 2))` とする。異なる Window が X11 側で重なることを許す。World の移動量やカメラ座標を X11 の整数に変換しない。

| 操作 | X11 への反映 |
|---|---|
| 移動・Swap・カメラ操作 | 寸法が同じなら位置の configure は不要。前後関係の変更時だけ X11 同士の順序を同期する |
| リサイズ・全画面 | 操作元 Seat の Viewport と共通の配置規則で目標を決める。制約と X11 の表現範囲を確認し、変化した寸法と X11 側の位置を一度要求する |
| クライアントからの ConfigureRequest | 寸法は共通の制約に通す。管理対象の絶対位置は WM が決める。受理しない場合も確定した X11 geometry を返す |
| ConfigureNotify・遅い Buffer commit | X11 の実寸と描画内容を更新する。WM の目標を上書きしたり、同じ要求を送り直したりしない |

入力は [通常のヒットテスト](wayland.md#入力位置の判定)を使う。目標配置でのコンテンツ左上を World の辺座標 `(L,T)` とすると、等倍時のローカル座標は `(x−L,T−y)`。Xwayland に渡すポインターは Surface ローカルのまま。X11 root 座標が必要なときだけ X11 側の左上を足す。補間中の表示位置や回転を重ねて適用しない。

例として、親の X11 左上が (960,540)、メニューが (1040,570) なら差は (80,30)。親のコンテンツ左上が World の (−400,900) のとき、メニューの左上は (−320,870)。親が移動してもこの差を保ち、各カメラで同じ場所を描画・判定する。

## Window の寿命

1. 管理対象の最初の MapRequest で WindowId を発行する。初期配置と `set_mapped(true)` を進める。ここで Buffer 到着を待つとマップできない。
2. [xwayland-shell-v1](https://wayland.app/protocols/xwayland-shell-v1) の serial で X11Surface と wl_surface を対応付ける。X11 通知と Wayland commit の順序に依存しない。マップ、関連付け、表示可能な内容が揃ってから描画・入力・Shell 一覧の対象にする。
3. Unmap で表示、フォーカス、Grab、Surface の対応を外す。同じ X Window の再マップでは ID を維持し、新しい Surface に関連付ける。Destroy またはサーバー切断で ID を廃止する。XID の再利用で古い操作を復活させない。
4. 通常の一時ダイアログも管理対象とする。`override_redirect` のメニューやツールチップは X11 の位置・順序を尊重し、グリッド配置、強制 configure、通常のフォーカス巡回から外す。親は有効な transient 関係、次に同じ X クライアント内で起動操作を受けた Window から決める。特定できなければ操作元の等倍画面を基準に独立表示し、別アプリの子にしない。

## 入力と選択データ

一つの X サーバーにつき X11 の操作元 Seat は同時に一つ。別々の X11 アプリもこの制約を共有する。Wayland の各 Seat のフォーカスは独立したままにする。

- Xwayland にだけ安定した一つの `wl_seat` を見せ、[単一 Seat への配送](wayland.md#入力に使う-seat-が一つの接続)を再利用する。クリックや明示的なフォーカス要求で操作権を移す。観察、ホバー、スクロールでは移さない。押下・Grab 中の競合は拒否し、後で再生しない。
- 旧経路の leave を完了してから新しい対象へ enter する。X11Surface のキーボード処理で X のフォーカスと `WM_TAKE_FOCUS` を扱い、同じイベントを wl_surface に二重送信しない。ロック、切断、対象消滅では押下と制約を解除する。相対移動とポインター固定は元の Seat に従う。
- 起動先は検証できた起動元と親を使い、共有サーバーの PID から推定しない。通常の close は対象の X Window に送る。共有接続を切断せず、自己申告の PID で kill しない。対象を安全に特定できない強制操作は拒否する。
- Clipboard と PRIMARY は操作元 Seat とだけ橋渡しする。引き継ぎ時に古いオファーと転送を失効させる。X11 内のアプリ同士を隔離する保証はない。XIM とアプリ間ドラッグは別々に互換性を確認する。

## 起動と障害処理

- `xwayland: false` では起動しない。試作版は有効時に [Smithay 0.7.0 の XWayland::spawn](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xserver.rs.html) でセッション開始時に起動する。Smithay が DISPLAY と待受ソケットを確保するため、現行の先行 bind を併用しない。初回接続まで遅延する現行版との差は起動時間とアイドル負荷で比較する。
- [WaylandControl](../../crates/axial-wl/src/wayland.rs) は返された Client を dispatch 対象に登録する。Smithay の `XWaylandClientData` の compositor state を使い、Axial の接続別上限と配送情報は user data から参照する。通常の接続と共通の参照箇所で解決し、専用接続だけに XWayland Shell を許可する。
- `ProtocolState` が両ハンドラを実装する。[X11Wm::start_wm](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xwm/mod.rs.html) は同じ型の LoopHandle を要求するため、WL 内の `EventLoop<ProtocolState>` の FD を Core の `EventLoop<Runtime<W>>` で監視する。同一スレッドで準備完了時のみ待ち時間ゼロで dispatch する。Ready で XWM を開始し、起動アプリと専用 D-Bus に DISPLAY を公開する。通常の Wayland 処理を止めて Ready を待たない。
- 起動失敗は理由を通知し、Wayland の起動を続ける。切断時は当該 XWM のイベントソース、選択データ、入力経路、Window だけを片付ける。既に失われた X11 接続は復元できない。試作では再ログインで再起動する。内蔵コードの panic は Axial 全体に及ぶため、対象の消滅と通信失敗を通常の終了経路で扱う。

## 比較と採否

`dev` の Satellite 版には [#560](https://github.com/Supreeeme/xwayland-satellite/pull/560) を適用し、終了時クラッシュの有無を比較に混ぜない。同じ操作列で次を確認する。

| 段階 | 合格条件 |
|---|---|
| 隔離した Headless | X11 と Wayland の混在、再マップ、親子の破棄順を試す。X サーバー停止後も Wayland アプリと入力が生きている |
| 複数のカメラ | World で離れた X11 Window を二つ用意し、負の座標の目印を別倍率からクリックする。X11 内で重なっていても正しい対象とローカル座標が届く。閲覧専用の追加・削除で RandR、configure、フォーカスに変化がない |
| 競合 | キー押下中・ドラッグ中の横取りを拒否し、解放後に引き継げる。切断後に押しっぱなし、二重入力、前の Seat のクリップボード転送が残らない |
| 実機 | 横・縦 4K と MCP で Discord のメニュー・文字入力、Endfield の全画面・照準・相対移動、物理ロック中の独立 Seat を確認する |

比較時は WindowId、XID、操作元 Seat、X11 geometry、WM の Rect、イベント順を記録する。入力本文は記録しない。位置ずれと入力停止を個別に評価し、既存の X11 操作、常駐コスト、追加コード量も比較する。採用時に Satellite 起動経路・依存・導入手順をまとめて置き換える。改善を確認できなければ `dev` に統合しない。
