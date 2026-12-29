# Xwayland の直接統合

[English](../en/xwayland.md) · [設計の目次](architecture.md) · [現行の X11 設定](guide/settings.md#x11-アプリを使う)

**試作中**　`xwayland: true` でシステムの Xwayland を起動し、[Smithay 経由で X11 のウィンドウ管理を行う](../../crates/axial-wl/src/wayland/xwm.rs)。実機で Satellite 版と比較して採否を決める。

## 初版の範囲

**X11 と Wayland のアプリを併用して普段の作業ができること**を初版の基準にする。別の Viewport から見ても、アプリの位置・解像度・入力先は変わらない。

起動・終了、移動、リサイズ、全画面と復元、メニュー、キーとマウスに加え、**日本語入力、双方向のコピー＆ペースト、選択した文字の中クリック貼り付け**を必須とする。

1 セッションに Xwayland は一つ。X11 から見える画面は一枚、操作する Seat は同時に一つ。Axial 側の画面数や Seat 数は制限しない。

### 現象

横 3840×2160、縦 2160×3840、MCP 1280×720 の構成では、縦画面と MCP が X11 上の同じ原点に出た。Satellite 0.8.3 のログには同じ Surface の表示寸法が横→縦→横と変わり、仮想画面と実画面が交互に主画面になる記録がある。[出力への進入](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/server/event.rs#L197-L241)から[フォーカスと主画面の設定](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/xstate/mod.rs#L1381-L1438)が呼ばれる。入力停止との因果は未確定。[一時画面の削除で Satellite が終了する問題](guide/workarounds.md#xwayland-output)は別件。

## 責務

```text
X11 app ─ Xwayland ┬─ X11Wm ───────┐
                   └─ wl_surface ──┤
Wayland app ── xdg + wl_surface ───┤
                                   ↓
                          WL   プロトコル処理
                                   ↓
                          Runtime WindowId + Surface ↔ WM 配置
                                   ↓
                              描画・入力判定
```

| 所有者 | 決めること |
|---|---|
| `axial-wl` | Xwayland の接続、XWM、XID と Surface の対応、X11 に公開する出力と入力機器、プロトコルへの応答 |
| `axial` の Runtime | セッション内の WindowId、起動元 Seat の解決、マップ中の Surface と Texture、既存の描画・入力経路への接続 |
| `axial-wm` | World の目標 Rect、順序、フォーカス方針、サイズ制約、最大化・全画面・復元 |

[Desktop の Window 表](../../src/desktop.rs)は XDG と X11 の両方を `Toplevel` として保持する。X11 は関連付け解除後の後始末にも使うため、対応する `WlSurface` を保持する。描画、ヒットテスト、WMC、Shell、RD、MCP で同じ配置とバッファを使う。

## X11 に見せる画面

Xwayland 専用の `wl_output` を一つ公開する。起動時の主画面の**設置方向を反映した等倍寸法**と Hz を採用する。Headless では起動時の出力を使う。左上 (0, 0)、Scale 1、Transform normal とし、X サーバーの生存中は固定する。対応する xdg-output も同じ配置を返す。KMS、描画先、Seat、操作可能な Viewport は追加しない。

- [出力の公開先](../../crates/axial-wl/src/wayland/screencopy.rs)で接続を区別する。Xwayland には専用出力だけを、通常のアプリ・Shell・取得接続には従来の出力だけを公開する。X11 内の Surface の出入りと、Shell に伝える各 Window の実際の可視範囲を分ける。
- カメラ移動、ズーム、出力の抜き差し、RD・MCP の開始と終了で RandR の構成や主画面を変更しない。表示先の増減から X11 の configure やフォーカス要求を生成しない。
- 横 4K が主画面なら、MCP が 1280×720 で観察しても X11 の画面は 3840×2160 のまま。X11 アプリ内で別のモニターは選べないが、Axial ではどの画面にも同じ Window を表示できる。

### 座標とサイズ

X11 の root は有限で左上原点。World は負の座標も持つ [上向き正の Rect](wm.md#world-と-rect)。管理対象の各 Window は X11 側の位置と World 側の位置を独立に持つ。X11 側では root の中央に置き、各軸の開始位置を `max(0, floor((root の長さ − Window の長さ) / 2))` とする。異なる Window が X11 側で重なることを許す。World の移動量やカメラ座標を X11 の整数に変換しない。

| 操作 | X11 への反映 |
|---|---|
| 移動・Swap・カメラ操作 | 寸法が同じなら位置の configure は不要。前後関係の変更時だけ X11 同士の順序を同期する |
| リサイズ・全画面 | 操作元 Seat の Viewport と共通の配置規則で目標を決める。制約と X11 の表現範囲を確認し、変化した寸法と X11 側の位置を一度要求する |
| クライアントからの ConfigureRequest | 寸法は共通の制約に通す。管理対象の絶対位置は WM が決める。受理しない場合も確定した X11 geometry を返す |
| ConfigureNotify・遅い Buffer commit | X11 の実寸と描画内容を更新する。WM の目標を上書きしたり、同じ要求を送り直したりしない |

通常サイズでは、グリッドで決めた枠の内側で [WM_NORMAL_HINTS](https://xorg.freedesktop.org/archive/current/doc/xorg-docs/icccm/icccm.html#WM_NORMAL_HINTS_Property) の基準寸法、リサイズの刻み、縦横比を考慮する。端末の文字や映像を引き伸ばさず、入力も実寸に合わせる。刻みと比率が両立しない場合は刻みを優先する。最大化・全画面では枠を埋める。

入力は [通常のヒットテスト](wayland.md#入力位置の判定)を使う。目標配置でのコンテンツ左上を World の辺座標 `(L,T)` とすると、等倍時のローカル座標は `(x−L,T−y)`。Xwayland に渡すポインターは Surface ローカルのまま。X11 root 座標が必要なときだけ X11 側の左上を足す。補間中の表示位置や回転を重ねて適用しない。

例として、親の X11 左上が (960,540)、メニューが (1040,570) なら差は (80,30)。親のコンテンツ左上が World の (−400,900) のとき、メニューの左上は (−320,870)。親が移動してもこの差を保ち、各カメラで同じ場所を描画・判定する。

## Window の寿命

1. MapRequest で初期配置と `set_mapped(true)` を進める。ここで Buffer 到着を待つとマップできない。
2. [xwayland-shell-v1](https://wayland.app/protocols/xwayland-shell-v1) の serial で X11Surface と wl_surface が関連付いた時点で、管理対象に WindowId を発行する。Wayland の初回 commit が先に届いていても同じように扱う。表示可能な内容が揃ってから描画・入力・Shell 一覧の対象にする。
3. Unmap で表示、フォーカス、Grab、Surface の対応を外す。同じ X Window の再マップでは ID を維持し、新しい Surface に関連付ける。Destroy またはサーバー切断で ID を廃止する。XID の再利用で古い操作を復活させない。
4. 一時ダイアログは管理対象とする。メニューや候補窓などの `override_redirect` はグリッド配置やフォーカス巡回から外す。`WM_TRANSIENT_FOR` をたどって親の管理対象 Window を求め、描画と入力に同じ相対座標を使う。親の指定がなければ XRes で確認できた同一プロセスの Window を優先する。候補が複数ならその中のフォーカス先を使う。別プロセスの IME 候補窓などはフォーカス中の X11 Window を基準とする。基準を決められない場合は表示しない。
5. アプリからの `_NET_ACTIVE_WINDOW` は X11 を操作する Seat からのアクティブ化要求として扱う。最小化からの復元、ロック中や Grab 中の制限は通常の WM の規則に従う。

## 入力

一つの X サーバーにつき X11 の操作元 Seat は同時に一つ。別々の X11 アプリもこの制約を共有する。Wayland の各 Seat のフォーカスは独立したままにする。

- Xwayland にだけ安定した一つの `wl_seat` を見せ、[単一 Seat への配送](wayland.md#入力に使う-seat-が一つの接続)を再利用する。クリックや明示的なフォーカス要求で操作権を移す。観察、ホバー、スクロールでは移さない。押下・Grab 中の競合は拒否し、後で再生しない。
- 旧経路の leave を完了してから新しい対象へ enter する。X11Surface のキーボード処理で X のフォーカスと `WM_TAKE_FOCUS` を扱い、同じイベントを wl_surface に二重送信しない。ロック、切断、対象消滅では押下と制約を解除する。相対移動とポインター固定は元の Seat に従う。
- XWM と Wayland のソケットは独立している。X11 のフォーカス切替時だけ XRes の応答を待ち、最初のクリックより前に X サーバーが重なり順とフォーカスを反映するようにする。
- 起動先は確認できた起動元と親で決める。通常の close は対象の X Window に送る。共有サーバーの切断や他アプリの終了を防ぐため、初版では X11 への強制切断・kill は受け付けない。

### クリップボードと主選択

[Seat ごとの選択と XWM の連携](../../crates/axial-wl/src/wayland/xwm/selection.rs)では、通常のコピー（`CLIPBOARD`）と中クリックで貼る主選択（`PRIMARY`）を独立に扱う。貼り付け時に要求された形式だけを FD 経由で転送する。履歴は Shell が管理する。

- **X11 から Wayland へ**　XWM 接続の通番で各 Seat が X11 にフォーカスしていた区間を記録する。所有者変更の通知（XFixes）が遅れても、その区間の通知だけを操作元 Seat に対応付ける。Wayland で新しくコピーすると、対象の選択について古い通知と形式一覧（`TARGETS`）の応答が失効する。
- **形式一覧の到着前**　所有者変更を受け付けた後、同じ Seat が Wayland に移ると、貼り付け先に限り `CLIPBOARD` の `text/plain;charset=utf-8` と `text/plain` を仮に提示する。要求はその所有者の時刻を指定して X11 に送り、ほかの入力は待たせない。所有者変更の通知前には新しい内容を取得できる保証はない。
- **形式の確定**　上記の両形式が揃い、ほかに X11 の制御用ターゲットや従来のテキスト形式しかなければ、GTK 3 が受信中の転送を取り消さないよう、貼り付け先の提示を維持する。PNG など別の形式がある場合は一覧を更新し、照会を拒否されたら仮の提示を取り下げる。`PRIMARY` と履歴管理クライアントには確定した形式だけを提示する。
- **Wayland から X11 へ**　操作元 Seat が X11 にフォーカスした時と、その間に選択が変わった時に形式を伝える。読み出しにはその Seat の X11 フォーカスと読み取り権限が必要。X11 由来の選択を X11 に送り返さない。
- 別 Seat への引き継ぎ、操作元のロック・切断、Xwayland 終了時は、XWM が提示した選択を取り下げる。古い要求を新しい Seat に転送しない。Wayland アプリが所有する選択は消さない。同じ X サーバー内のアプリ同士は隔離されない。

**コピー元の Seat**　Wayland アプリが別の Seat の `wl_data_device` にコピーを要求しても、直近の入力シリアルが操作元を示す場合だけ、書き込み先を補正する。操作元の Seat をアプリが取得済みで、入力先・キーボードフォーカス・ロックの条件を満たす必要がある。貼り付けの権限は変わらない。操作元の Seat が見えないアプリでは主 Seat に書き込まない。[GTK 3 での回避策](guide/workarounds.md#gtk-clipboard)も参照。

GTK 3 の画像転送（INCR）では InputOnly Window のプロパティ削除を監視する。配色の変更時は XSettings の `Net/ThemeName` を更新し、次の X11 操作を待たずに送信する。

`run.sh`、テスト、Linux のパッケージビルドは [ビルドスクリプト](../../packaging/cargo.py) で、固定した Smithay のコピーに[XWM の修正](../../packaging/patches/smithay-xwm.patch)、[Seat 判定と選択通知の制御](../../packaging/patches/smithay-selection.patch)、[カーソルの配送](../../packaging/patches/smithay-cursor.patch)、[同期した子 Surface の修正](../../packaging/patches/smithay-subsurface.patch)を適用する。Cargo の共有キャッシュは変更しない。

直接ビルドする場合も次のコマンドを使う。`cargo build` 単独では修正が入らず、Wayland から GTK 3 の X11 アプリへ 64 KiB 以上の画像を貼ると止まる場合がある。

```sh
python3 packaging/cargo.py build --locked -p axial -p axial-ui
```

### 日本語入力

[アプリ起動時の IME 設定](../../src/runtime/clients.rs)を共通で使う。Wayland アプリは従来の [Seat ごとの IME](wayland.md#ime-seat) を維持する。X11 アプリには GTK・Qt の入力モジュールと XIM を利用できる環境を渡す。

- `ime: fcitx5` では `XMODIFIERS=@im=fcitx` を設定する。専用 D-Bus では起動時の DISPLAY を使う。共有バスでは XWM の準備後に [OpenX11Connection](https://github.com/fcitx/fcitx5/blob/master/src/modules/dbus/dbusmodule.cpp) で接続し、他の接続を維持する。
- `ime: ibus` では `XMODIFIERS=@im=ibus` を使い、`ime: inherit` では入力設定を継承する。直接起動と専用 D-Bus 経由の起動で DISPLAY と IME 設定を揃える。
- X11 に送ったキーは Wayland の IME に重ねて送らない。X11 の候補窓は別プロセスでも入力先 Window を基準に位置を変換し、キーボードフォーカスを奪わない。操作元や入力先が変わるときは旧入力先にフォーカス喪失を伝える。変換途中の文字を新しい入力先へ渡さない。XIM や入力モジュール内の変換モードは Seat ごとの独立を保証しない。

## 起動と障害処理

- `xwayland: false` では起動しない。有効時は [XWayland::spawn](https://github.com/Smithay/smithay/blob/d54371145b17a8408d28ba9948af90f2887a9e36/src/xwayland/xserver.rs) が待受ソケットを確保する。起動時にアプリと専用 D-Bus へ DISPLAY を渡し、Ready を待つ間も Wayland の処理を続ける。
- [WaylandControl](../../crates/axial-wl/src/wayland.rs) は返された Client を dispatch 対象に登録する。Smithay の `XWaylandClientData` の compositor state を使い、Axial の接続別上限と配送情報は user data から参照する。通常の接続と共通の参照箇所で解決し、専用接続だけに XWayland Shell を許可する。
- Ready で `X11Wm::start_wm` を呼ぶ。WL 内の `EventLoop<ProtocolState>` の FD を Runtime の `EventLoop<Runtime<W>>` で監視し、通知時だけ同じスレッドで待ち時間ゼロで dispatch する。
- 起動失敗は理由を通知し、Wayland の起動を続ける。Xwayland が終了したら当該 XWM のイベントソース、入力経路、Window だけを片付ける。Xwayland の再起動には再ログインが必要。

## 初版の合格条件

`./test.sh case xwayland` の [GTK 3 ケース](../../tests/cases/xwayland/test.py)は、別々の Seat からの最初のクリック位置とキー入力、全画面化と復元後の実寸、Xwayland 終了後の Wayland アプリへの入力を確認する。

クリップボードの検証では X11 の `TARGETS` 応答を止め、Wayland 側で貼り付けと別のキー入力を行う。応答を再開すると最初の貼り付けで新しい日本語を受け取れること、双方向の PNG が元の画素と一致すること、別 Seat の画像が残ること、主選択を更新しても通常のコピーが変わらないことを確認する。

実機では両アプリが X11 経由で動いていることを確認し、[終了時クラッシュの修正](https://github.com/Supreeeme/xwayland-satellite/pull/560)を適用した Satellite 版と同じ操作で比較する。

| 対象 | 合格条件 |
|---|---|
| Discord | 移動・リサイズ後もメニューの表示とクリック位置が一致する。閉じて再度開ける |
| 日本語入力 | Discord と XIM 対応アプリで半角／全角を繰り返し切り替え、移動後も入力欄付近で候補を選択・確定・取消できる。変換中にフォーカスを変えても別の入力欄に確定されない |
| コピー＆ペースト | X11 と Wayland の間で日本語と PNG を双方向に貼れる。スクリーンショットを Discord に貼れる。選択文字の中クリック貼り付けで通常のコピー内容が変わらない |
| Endfield | 全画面の切り替えや別アプリからの復帰後もキーと相対マウスで操作でき、フォーカスを外すとポインター固定が解除される |
| 横・縦 4K と MCP | 閲覧を始めても終えても表示と手元の入力が変わらない。操作を引き継いで戻しても押しっぱなしや二重入力が残らず、別 Seat の Wayland クリップボードを読み出せない |

位置ずれと入力停止は個別に判定する。X11 と Wayland 間のドラッグ＆ドロップは別途扱う。Satellite の置き換えは、上の操作と日常利用への影響を確認して決める。
