# Wayland・入力・Shell

[English](../en/wayland.md)

[設計の目次](architecture.md) · [API 対応表](wayland-api.md) · [座標系](wm.md#world-と-rect) · [フレーム通知](frames.md#frame-callback)

## 公開する機能

Smithay を利用する。`wl_compositor`、`wl_shm`、`wl_subcompositor`、`wl_output`、`wl_seat`、`xdg_wm_base` に加え、シェルに `zwlr_layer_shell_v1`、`zxdg_output_manager_v1`、`ext_foreign_toplevel_list_v1` を提供する。GPU 共有の条件を満たす場合は `zwp_linux_dmabuf_v1` を公開する。既定の `decorations: none` は xdg-decoration v1 に ServerSide、KDE server-decoration に None を通知する。Axial はタイトルバーを描かない。`client` はアプリ側の装飾を選ぶ。

[通常のビルド](../../packaging/cargo.py) では `packaging/cargo.py` が固定版の Smithay と wayland-backend のコピーにパッチを適用し、`wl_compositor` v7 と `wl_fixes` v2 を公開する。パッチを適用せずに `cargo build` を直接実行した場合はそれぞれ v6 と v1 になる。

`wl_compositor` v6 以降で作成した `wl_surface` には、作成時に推奨倍率 1 と向き `normal` を一度通知する。同じ Surface を複数の Viewport が共有するため、ズームと回転は Viewport ごとに合成時に適用する。アプリは別の倍率や向きの Buffer も提出できる。

v7 の `wl_compositor.release` 後も作成済みの Surface と Region を使える。`wl_surface.get_release` は次の Commit で最後に Attach したバッファを対象とし、その利用が終わると要求ごとに `wl_callback.done(0)` を一度送る。解放通知を要求したのに新しい Attach がない場合や最後の Attach が NULL の場合は Commit 時に `wl_surface.error.no_buffer` となる。同期した子 Surface や DMA-BUF の扱い、`wl_buffer.release` との関係は [Commit ごとの解放通知](buffers.md#commit-ごとの解放通知) を参照。

`wp_viewporter` の切り抜きと拡縮は Buffer Transform と Scale を適用した Surface 座標で扱う。出力先の寸法で描画と入力を判定し、サンプリング時には切り抜き範囲を Buffer 座標へ戻す。DMA-BUF の Y 反転は最後に適用する。

要求・イベント・エラー・オブジェクトの寿命は各 Wayland プロトコルの仕様に従う。必要な関連 Interface を含め、実装した Version の必須要件を満たす。未実装の Extension は公開しない。

前面化には Seat のフォーカスと入力シリアルを検証した有効期間 5 秒の単発トークンを使う。Seat の再割り当て時に失効させる。クリップボード管理 API は認可した Shell と `clipboard_helpers` に限定する。

プロセスをまたぐ親子関係も同じ重なり順で扱う。親を持つ子は Viewport 中央に初期配置し、親の前面化時にはモーダルな子へのフォーカスを優先する。WM が消費した相対移動はアプリに送らない。

Window の Popup は Grab を取得した Seat、または親 Window を操作した Seat の Viewport を基準に、初期配置と再配置のたびに制約を計算する。入れ子のメニューでは親 Popup の位置も考慮する。Layer の Popup はその Layer の出力に従う。

基本的な Toplevel・Popup・Subsurface・Cursor を扱う。Cursor は通常の描画経路で合成する。

### 接続ごとのリソース上限

1 接続の要求をまとめて処理した直後に、生存中のオブジェクトが合計 4,096 個、またはそのうち `wl_callback` が 64 個を超えていたら、その接続だけを切断する。クライアントの要求がない間にサーバーが作ったクリップボードの Offer なども合計に含める。`wl_surface.frame` と `wl_surface.get_release` の未完了の Callback は同じ上限に数える。処理中に完了した `wl_display.sync` の Callback は残らない。

通常のビルドでは Wayland バックエンドが ID の登録・解放時に件数を更新する。パッチなしのビルドでは確認のたびに全オブジェクトを数える。上限を超えたときだけ種類別に集計し、接続 ID、PID、取得できた実行ファイル名、Xwayland 接続かどうかをログに残す。Xwayland の接続は Axial が作成するため、PID と実行ファイル名が Axial 自身を指すことがある。クライアントには `wl_display.error` で超過した種類、実数、上限を伝える。

### DMS のクリップボード履歴

DMS 2.2.1 は `ext-data-control-v1` の主選択（PRIMARY）が変わっても古い Offer を破棄しない。隔離したセッションで文字選択を 4,100 回変更して通常コピーを 1 回行うと、DMS は全 4,109 個のうち `ext_data_control_offer_v1` を 4,101 個、`wl_callback` を 0 個保持した。通常のコピーだけを 4,101 回行った場合は 2 個の ID を再利用した。

[標準のビルド](guide/testing.md)では認可済みの接続のうち実行ファイル名が `dms` のものに限り、`ext-data-control-v1` の任意機能である主選択を無効にする。初回の通知と後の更新の両方が対象。通常のクリップボード履歴、他の管理クライアントの主選択、一般アプリの中クリック貼り付けは独立している。DMS が古い Offer を破棄するようになればこの例外を外せる。

### Shell と World

`ext-workspace-v1` では、すべてのデスクトップ出力を一つのグループにまとめ、共有 World を常時アクティブな読み取り専用 Workspace として通知する。Seat や Viewport の追加で Workspace は増えない。出力を後から bind した場合にも所属を通知する。KDE の出力順は接続中の実画面の登録順、続いて公開中の仮想出力の ID 順とし、先頭を主画面とする。取得専用の接続にはこれらの一覧を公開しない。

KDE idle は Seat ごとの無操作監視を共有する。疑似操作は要求元タイマーだけを更新する。Seat を指定できない KDE keystate は認可した Shell 接続に限定し、主 Seat のロックキーの状態を返す。

### グローバルの削除

通常のビルドで出力の公開を停止するときは、その出力を公開していた有効なレジストリにだけ `wl_registry.global_remove` を送る。通知と行き違いで届く `bind` を受け付け、通知先すべての待機が終わってから登録を削除し、名前を再利用できるようにする。

- `wl_fixes` v2 をバインドしている接続は、出力をバインドしていなくても通知ごとに `ack_global_remove(registry, name)` を一度返す。待機中の組と一致しない応答や重複は `wl_fixes.error.invalid_ack_remove` となる。
- v2 をバインドしていない接続に限り、公開停止から 5 秒の猶予を設ける。この期限を過ぎても v2 の応答は待ち続ける。`destroy_registry` で該当レジストリの待機を、切断でその接続の待機をすべて解除する。パッチなしのビルドでは全接続に 5 秒の猶予を適用する。

通常のビルドでは、生存中のオブジェクト数とは別に、応答待ちと猶予中の `(registry, name)` を合わせて 1 接続あたり 4,096 組まで保持する。超過すると `wl_display.error` で `no_memory` を通知し、その接続だけを切断する。

## Surface の状態確定

独立した Transaction System は導入しない。Wayland の Pending State と同期 Subsurface の原子性は Smithay の状態確定機構を利用する。

```text
Protocol Commit
    → Smithay State Applied
    → Reflect All Related Surface Changes
    → Notify WM / Apply Actions
    → Invalidate
```

- Commit の通知と実際の状態確定を区別する。
- 同期 Subsurface の未確定状態を独立して描画しない。
- 確定した親子の Content・Geometry・Order をすべて反映してから描画可能とする。
- 確定した Buffer を処理する際は、読み取りと必要な割り当てを検証し、失敗した場合は不整合な状態を描画せず Protocol に適合する失敗処理を行う。
- WM は単一の `update` 内で複数 Window を変更できる。
- 描画前に複数の Commit が確定した場合、順序どおりに状態を反映し、最新の確定済み状態を描画する。

原子性は EventLoop の処理境界によって確保する。非同期処理や外部 Protocol 要求をまたぐ原子性・Rollback は提供しない。

## Input

[物理 Seat](guide/settings.md#物理入力の-seat) は起動時に設定順で公開する。主 Seat の制御ソケットは `axial-seat0.sock` のままで、追加の物理 Seat に制御ソケットや専用 Viewport は作らない。

### 共有デバイスとキーボードフォーカス

1. 入力元ごとに割り当て先を設定順で持つ。同じパスは別 Seat にも指定できる。候補がなければ主 Seat、操作履歴がなければ候補の先頭を選ぶ。
2. 各機器の最初のキー押下・ボタン押下でその Seat を直近の操作先にする。共有機器は候補内で直近の Seat を一つだけ選ぶ。移動・スクロール・キーリピート・RD・MCP は選択を変えない。`next_seat` は押した物理キーボードの候補内で循環する。
3. キーの組み合わせ、ドラッグ、ジェスチャーが終わるまで、その機器の送り先を固定する。別機器で選び直しても解放は元の Seat に届く。キーとボタンは Seat とコードごとに最初の押下・最後の解放だけを渡す。切断時はその機器の押下分を取り除く。
4. 選んだ Seat の既存のキーボードフォーカス、Grab、IME、ショートカット、ロックの規則を使う。切り替えても各 Seat のウィンドウフォーカスは変えない。フォーカスのない Seat から別の Seat への再送もしない。単一 Seat 互換処理は送り先を選んだ後に適用する。
5. 再読込は全入力の解放後に行う。主 Seat は先頭の枠に固定する。名前の変わらない追加 Seat は元の枠を維持し、改名には使用中の物理枠を優先する。追加には空き物理枠、次に未接続の予備枠を使う。接続受付から切断処理完了までは借用しない。空き不足なら割り当て全体を保留する。削除時はフォーカス、IME、入力経路を解除して枠を返す。

### 入力の管理

WL は Input Device・Seat・Serial・Focus・Grab を管理する。WM は操作の消費・Focus 方針・Window 操作を決定する。

`keyboard-shortcuts-inhibit` は Seat とキーボードフォーカス中の Surface の組に適用し、メディアキーを含むショートカットを転送する。物理キーボードによる VT 切り替えと主 Seat の `Ctrl + Alt + Shift + Esc` による Axial 終了は手元に残す。抑止中の `Ctrl + Alt + Esc` はアプリに渡す。

`pointer-constraints` は同じ Seat のキーボードとポインターのフォーカスが一致するとき、移動時に有効化を判定する。Surface、入力領域、指定領域の矩形の共通部分で座標を制限する。固定中も相対移動は送る。複数矩形や除外領域を含む指定は有効化しない。

ポインターが別の Surface に入るときは、到着位置を `wl_pointer.enter` で通知する。進入までの移動量は新しい Surface に送らない。同じ Surface 内での移動は相対移動も通知する。

### Seat 単位の入力インターフェイス

物理デバイス、Wayland の仮想入力、RD からの入力は、入力元の境界で対象 Seat とイベントを確定し、共通の処理へ渡す。キー・ボタンの押下と解放、ポインタ移動、スクロールは Seat ごとに順序を保ち、同じ規則で WM 操作とクライアントへの転送を判断する。

Seat の事前確保、接続への貸し出し、Viewport への割り当ては Axial が管理する。外部入力はその接続に許可した Seat にだけ送る。未割り当て時に別の Seat や Viewport へ転送しない。同じ Viewport を操作する複数の Seat でも入力状態を分け、切断時は該当 Seat の押下を解放してから返却する。

外部公開には、許可した Seat への配送を保証できる既存の Wayland プロトコルを優先する。入力元ごとのプロトコルや接続方式は共通処理に持ち込まない。

<a id="ime-seat"></a>
### Seat ごとの IME 分離

アプリが入力元 Seat の `text-input-v3` を有効にすると、Axial がその Seat の `input-method-v2` と仲介する。Fcitx5 は 1 プロセスで辞書と学習データを共有する。入力モードを分けるには Fcitx5 の `ShareInputState=No` を使う。Axial は利用者の設定を書き換えない。

- **接続**　固定 Seat には起動時、予備 Seat には貸し出し時に専用の Wayland 接続を渡す。[WMC と同じ仕組み](#入力に使う-seat-が一つの接続)で所有者の `wl_seat` だけを公開し、IME と仮想キーボードをその Seat に限定する。閲覧専用の接続には割り当てない。
- **入力欄の引き継ぎ**　キーボードが複数でも、文字入力を一つの Seat だけで作る接続では、操作元のキーボードを使って入力欄を引き継ぐ。同じ接続の別窓も含め、前の Seat はフォーカスを失う。前の変換を破棄し、新しい所有者の入力欄が有効になってから確定を許す。
- **切り替え直後のキー**　入力欄の `enter` からアプリの `enable`、Fcitx5 の Grab 取得と応答までに届くキーを、XKB に渡す前に Seat ごとに保留する。押下中のキーがあれば保留を始めない。今回の有効化に対する `commit` で順に配送する。応答がなくても 16 ms の期限または押下・解放計 32 件で通常の配送に戻す。他の Seat は待たない。
- **保留の取り消し**　フォーカスを失ったら保留キーを破棄する。有効化後に保留を始めた場合は同じ窓でも入力欄の切り替えで破棄する。最初の有効化より前に保留したキーは、GTK がフォーカス取得時に続けて送る `enable → disable → enable` をまたいで保持する。
- **変換の寿命**　候補と確定先はその Seat の入力欄に従う。同じ入力欄をフォーカスしたまま Viewport を移動・切り替えしても変換を維持する。予備 Seat の返却時に専用接続を閉じ、未確定の変換と Grab を解除する。再貸し出し時は新しい接続を使う。
- **対応範囲**　入力欄を有効にしていない Seat から別 Seat の入力欄への代理確定は行わない。GTK・Qt の `fcitx` モジュールは D-Bus で Fcitx5 に直接接続するため、この分離の対象外。同じ入力欄での同時変換も保証しない。

<a id="ime-routing"></a>
### RD のキーと IME の配送（#44・#45、調査中）

- Windows 側で半角／全角の 1 操作を evdev 41 の押下・解放各 1 件に揃える。[入力統計](guide/remote-desktop.md)は件数しか示さない。送信数が正常なら、同じ操作が対象 Seat でどのキーとして届いたかを確認してから修正箇所を決める。
- Runtime は割り当てと[ロック範囲](#画面ロック)を管理し、WL は仮想キーボード作成時の Seat と現在の割り当てで配送を判断する。IME が消費したキーを重ねて送らない。未処理キーは元の Seat のフォーカス先だけに 1 回届ける。
- 操作対象の Seat が独立した Viewport を使っている場合は物理ロック中も IME の未処理キーを受け取れる。単一 Seat だけを扱うアプリには、そのアプリが使うキーボードへ一度だけ届ける。割り当て解除後は返送を拒否する。
- 同一接続で物理ロックの前・最中・解除後を比較する。Wayland では入力メソッドの Grab、仮想キーボードからの返送、アプリへの配送を分けて調べる。Konsole の Fcitx5 D-Bus 経路では仮想キーボードの返送を前提としない。診断に入力本文や一般キーの履歴は残さない。

### 入力に使う Seat が一つの接続

WL は接続ごとに、生きている `wl_keyboard` と `wl_pointer` が属する Seat を機器種別ごとに数える。`wl_seat` の取得だけでは数えない。単一 Seat の機器だけをその配送先へ転送する。たとえばキーボードを全 Seat、ポインターを一つだけ取得した接続では、キーは入力元のキーボードに届く。両種別が別々の単一 Seat にある場合は対応を推測せず、通常配送を維持する。

全 Seat の機器を取得して一つしか扱わないアプリには [`single_seat_apps`](guide/settings.md#single-seat-apps) で主 Seat だけを公開できる。公開する機器を限定しても、実際に操作する Seat や権限は変えない。

| 対象 | 入力元の決定 |
|---|---|
| 通常の Window | クリック・方向フォーカス・WMC・復元で同じ引き継ぎ判定を使う。キーやボタンの押下中・Grab 中は操作を奪わない。拒否したクリックは再生しない。ホバーとスクロールでは切り替えない。 |
| 所有 Seat が決まった Layer | Runtime が管理する専用接続の所有 Seat に固定する。[WMC](wmc.md#panel) では起動元を使い、最初のキーボードフォーカスから有効にする。他 Seat のクリックで引き継がない。 |
| 所有者のない Layer・セッションロック | 通常の Seat ごとの配送を維持する。Overlay や排他的キーボード指定だけでは所有権を与えない。 |

- パネルの専用接続は一つの所有 Seat と対象 Viewport に限定する。Runtime は起動時に所有 Seat と出力を接続に記録し、子プロセスに `WAYLAND_SOCKET` で渡す。クライアントが指定した名前や出力は権限の根拠にしない。所有者以外にはその Layer をフォーカス・ヒット判定の対象にせず、同じ Viewport の他 Seat の操作を妨げない。
- 専用接続には所有者の `wl_seat` だけを公開する。Smithay の実際の Seat にバインドするため、キーボード、ポインター、文字入力、クリップボードは機器の作成順にかかわらず同じ Seat に属する。
- 各 Seat は Layer の背後の Window ID を保持する。非表示・消滅時はその Window を選んでいた Seat だけが次の候補を選ぶ。自動選択で他 Seat から単一 Seat 接続のフォーカスを奪わない。
- Layer のマップと機器の作成はどちらが先でもよい。両方が揃いフォーカスがあれば、最初のキーより先に `enter` と修飾状態を届ける。切り替えでは旧経路の `leave` を先に送り、キー・修飾・ポインターを二重配送しない。
- フォーカス、押下状態、Grab、シリアル、IME とクリップボードの認可は入力元に残す。クライアントから返る Seat 指定は同じ接続の対応で解決する。他の接続や物理ロック画面の状態は変更しない。
- 転送したポインターの `set_cursor` と `set_shape` は、同じ接続・配送先に対する有効な `enter` のシリアルを照合し、入力元のカーソルだけを変更する。Xwayland のカーソル画像もこの経路で表示し、描画に応じて Frame Callback を完了する。
- 機器の追加・破棄時に配送先を再判定する。Viewport の付け替えでは入力元を維持する。予備 Seat の返却時は進行中の操作を取り消し、修飾キーのロック状態と配送先をリセットする。所有者の割り当てや操作権限が失効したパネルは閉じる。別 Seat に移さない。

### 入力位置の判定

物理画面間の移動は[実画面の配置](outputs.md#実画面の配置)で解決する。出力内では Runtime が WM の論理 Layout と WL の確定済み SurfaceTree から Hit Test を行う。

```text
Output Position
    → World Position (target viewport)
    → Window Position (target rect)
    → Surface-local Position
    → Input Region Test
```

- 描画順序の逆順で探索する。
- クリック、フォーカス移動、境界判定、グリッド操作には Window と Viewport の目標配置を使う。補間途中の矩形は入力判定に使用しない。例えば移動中の Window は到着位置でクリックでき、出発位置に残って見える部分では新たにヒットしない。
- Surface の入力領域、確定済み Content の配置、既存の Grab は引き続き尊重する。Shader の視覚効果だけで入力領域を広げない。
- 装飾・Popup・Subsurface・Input Region・Cursor の扱いを区別する。
- WM の操作判断は Protocol 上の Grab や Serial の規則を無効化しない。

### タブの切り離しと再結合

[`xdg-toplevel-drag-v1`](wayland-api.md#xdg-toplevel-drag-v1) に対応したアプリは、`wl_data_device.start_drag` の前に未使用のデータソースを予約する。既存のウィンドウは開始前に、切り離したタブの新しいウィンドウは開始後に `attach` できる。

- [Wayland 側](../../crates/axial-wl/src/wayland/drag.rs) は押下した Seat、シリアル、操作元の Surface を照合する。データ転送とドロップの成立判定は Smithay が受け持つ。
- ポインターを一つだけ使う接続に入力を転送している間も、ドラッグ開始の検証とウィンドウ移動は入力元の Seat で行う。ドロップ先には、その接続のポインターに対応する `wl_data_device` で通知する。
- ウィンドウが表示されると、WM はウィンドウの左上から指定された位置を、Viewport の倍率とグリッドに合わせてポインターに寄せる。ドロップ先を探すときは、この Seat に限って移動中のウィンドウとその子 Surface を通過する。
- ウィンドウをアンマップまたは破棄すると関連付けが外れる。同じドラッグ中に再び切り離す場合は `attach` を呼び直す。
- 背景など、データの受け取り先がない位置でボタンを離した場合も、ウィンドウの移動は完了する。`dnd_drop_performed` の後に `cancelled` でデータ転送の中止を伝える。Seat のリセットなどで操作自体を中断した場合は `cancelled` だけを送り、アプリがタブを元に戻す。

## セッションとシェル

- アプリとシェルに同じ Wayland 接続先と IME 設定を渡す。親の X11、固定の Wayland FD、起動トークン、別ウィンドウの CLI 接続は継承しない。ホーム、アプリ設定、認証状態は利用者のものを使う。既存の別プロファイルは移動・削除しない。
- `xwayland: true` ではセッションごとに一つの Xwayland を起動し、起動アプリと専用 D-Bus に `DISPLAY` を渡す。[内蔵 XWM](xwayland.md) は固定の一画面を公開する。起動失敗や切断時も Wayland セッションは継続する。
- ショートカット起動には操作した Seat の新しい `XDG_ACTIVATION_TOKEN` を渡す。初回表示までに有効なトークンを受け取った場合は、その Seat の Viewport に初期配置してフォーカスする。表示済みの Window の Activate はカメラ操作として扱う。
- 親 Window があればその入力先を優先する。起動元の判定には Wayland 接続の PID とその祖先に届いた直近の入力、WM が起動した存命の子プロセスを使う。プロセスの親子関係から Shell 権限を与えない。
- フォーカスが変わっても、起動元の判定には直近 5 秒の入力を使える。失効した入力シリアルは再利用しない。
- 起動元を追跡できない場合、直近 5 秒にショートカットからプロセスを起動したか、信頼済み Shell の Layer を操作した Seat が一つなら、その記録を新規 Window の配置に一度だけ使う。候補が複数または不明なら主 Seat に配置する。Seat の割り当て解除時に記録を破棄する。
- YAML の `shell` はセッション開始時に実行する argv。通常ウィンドウ起動と同じ処理で子プロセスを管理する。シェル終了後もセッションを維持する。
- 接続時の PID が Shell 本体と一致するか、Shell の直接の子で実行ファイルが起動時の `shell_helpers` のいずれかと一致すれば、Shell 接続として認可する。実行ファイルはデバイス番号と inode で照合する。孫プロセスや別途起動した同名のアプリには権限を付与しない。
- `clipboard_helpers` は起動時に登録した実行ファイルのデバイス番号と inode で照合する。コピー元から独立して動作するため親 PID は問わない。追加で公開するのは `ext-data-control-v1` と `wlr-data-control` のみ。履歴は Shell が管理する。
- `zwlr_layer_shell_v1` の Background、Bottom、通常ウィンドウ、Top、Overlay の順に合成する。Layer は出力の座標に固定し、WM カメラによる移動やズームを適用しない。ヒット判定は描画の逆順を用いる。
- RD の接続時に追加した Viewport も Shell に `wl_output` として公開し、Shell がその出力に作成した Layer を合成する。実画面と同様、描画した Surface と Window の出入りを出力ごとに通知する。Shell が最初の描画後に出力をバインドした場合も、その時点で表示中の Window を通知する。
- 通常の初期配置、最大化、全画面の矩形は [Window の配置規則](wm.md#window) に従う。Seat 指定のない最大化・全画面要求では、対象にフォーカスしている Seat のうち、直近の入力を対象へ届けた Seat を優先する。キーボードの対話指定と既存の Grab を尊重する。

## Shell からの Window 操作

認可した Shell 接続に `zwlr_foreign_toplevel_manager_v1` v1 を公開する。一般 Client の一覧取得は `ext_foreign_toplevel_list_v1` を使う。Handle はマップ期間に限り有効とする。

Activate は要求した Seat の操作先に適用する。未割り当て、ロック対象、Grab 中、排他的 Layer の表示中は受理しない。対象が最小化中なら復元し、前面に出してフォーカスする。[WMC の `move`](wmc.md) と同じく、最大化・全画面を含めて Window の World 上の矩形を保ち、対象全体が入るよう必要な分だけカメラをアニメーション移動する。パネルの予約領域は差し引かない。最小化解除だけではフォーカスを変更しない。

一部の Shell は全 Seat をバインドし、入力を受け取っていない Seat を Activate に指定する。指定した Seat にその接続のポインタもキーボードもない場合、同じ接続の Layer で直近 5 秒以内にクリックを受け取った Seat を一意に特定できれば、そのクリックを一度だけ使用する。他の Seat へ入力イベントを転送しない。

Noctalia 5.7.0 では、画面外や最小化中の Window も一覧から選ぶには、タスクバーのウィジェット設定で `show_all_outputs = true` にする。この版は最初の Seat のポインタだけを取得するため、追加の Seat でバーをクリックするには Shell 側の複数 Seat 対応が必要。

## 画面ロック

[ext-session-lock-v1](https://wayland.app/protocols/ext-session-lock-v1) を使い、認証とロック画面 UI は外部クライアントに任せる。Axial のロック範囲は物理画面に紐づく Viewport とその Seat に限る。World は分離しない。

信頼した IME の仮想キーボードは作成時の Seat に属する。ロック中、キーと修飾キーを転送できるのは、その時点で独立 Viewport に割り当てられた Seat だけとする。割り当て解除時に許可も解除する。

- 物理画面への通常入力と外部取得を停止し、既存の配信を終了する。追加出力も含め、ロック画面がない物理出力は不透明な単色で覆う。全実画面で切り替えを確認してから `locked` を通知する。
- ロック中は物理画面を外部向け一覧から除外し、名前を指定した取得・Seat の割り当て・外部入力も拒否する。
- 独立 Viewport の作成、取得、Shell と Seat 入力は継続する。許可された Portal の個別 Window 取得も継続する。ロック画面やロック中の手元のカーソルは含めない。
- ロッククライアントが異常終了してもロックを維持する。

## アイドル通知と抑止

Shell の自動ロックや消灯には [ext-idle-notify-v1](https://wayland.app/protocols/ext-idle-notify-v1) を使う。入力の有無は対象 Seat ごとに判定する。動画再生などによる自動動作の抑止には [idle-inhibit-unstable-v1](https://wayland.app/protocols/idle-inhibit-unstable-v1) を使い、対象 Surface が見えている間だけ有効にする。完全に覆われた場合も抑止を解除する。この可視性判定は描画を省略する最適化から独立させる。入力だけを監視する `get_input_idle_notification` と手動のロック要求には抑止を適用しない。

## ローカルの Seat と画面取得

- 起動時にしか Seat を検出しない GUI のため、Shell 起動前に `preallocated_seats` 個の予備 wl_seat を公開する。Wayland 上の ID は固定し、利用名と入力先は実行時に割り当てる。切断で返却する。予約数は同時に貸し出せる入力 Seat 数だけを決める。
- 予備 Seat が 1 個以上（既定 16）のとき `$XDG_RUNTIME_DIR/axial-pool.sock` を開く。本人所有で非公開の XDG_RUNTIME_DIR を使い、同一ユーザー内で共有する。
- Seat ごとに Wayland の Keyboard、Pointer、Focus、Grab、Serial、押下中のキー・ボタン、カーソルを分離する。切断時は押下を解放する。物理 Seat の取得用接続から入力を受け付けない。
- 1 Seat につき 1 接続、未処理要求は 1 件。入出力待ちは接続側で行い、EventLoop にコマンドと応答先だけを渡す。キャプチャ連続要求と通常描画の両方に実行機会を与える。
- [Control API](api/control.md) に操作とデータ形式を定める。[安定性](api.md)は機能ごとに区別する。

### カーソル単独の取得

許可済みの [取得元](wayland-api.md#ext-image-capture-source-v1) と追跡する `wl_pointer` を `create_pointer_cursor_session` に指定する。`ext_image_copy_capture_cursor_session_v1` はカーソルの出入りを `enter` と `leave`、取得元内の位置を `position` で通知する。移動だけでは画像を再送しない。

透過画像は `get_capture_session` で作るセッションを使い、ARGB8888 の SHM に受け取る。`hotspot` は次の `ready` で届く画像内の基準点を示す。同じカーソルセッションに対する 2 回目の `get_capture_session` は `duplicate_session` エラーとなる。取得元がなくなると画像セッションに `stopped` を送る。
