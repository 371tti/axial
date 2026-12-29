# 既知の問題・回避策・環境固有の挙動

[English](../../en/guide/workarounds.md) · [利用ガイド](../guide.md) · [対応中の作業](../../../todo.md)

症状から確認方法と回避策を探すためのページです。修正後も、同じ問題を再発させないために必要な判断はここに残します。

| 症状 | 状況 |
|---|---|
| [DMS からログアウトするとログイン画面に戻れない](#logout) | 手元で **Ctrl + Alt + Esc** を使う |
| [DMS の Island 横の空白でクリックが通らない](#dms-island) | **Scroll on empty strip** をオフにする |
| タイトルバーの閉じるボタンが反応しない | **Mod + Q** を短く押す。アプリ自体が応答しない場合は[強制終了の注意点](controls.md#よく使うキー)を確認 |
| [OBS が起動直後に終了する、画面取得の候補が出ない](#obs) | 4K ヘッドレス環境で修正確認 |
| [MCP の作業終了時に X11 アプリがまとめて落ちる](#xwayland-output) | `xwayland-satellite` の修正版を使う |
| [RD で Electron のウィンドウが見えても操作できない](#electron-seat) | Chromium で手元と RD の切り替えを実機確認 |
| [Seat を替えると GTK 3 で貼り付けられない](#gtk-clipboard) | 貼り付け先を Seat ごとに別プロセスで開く |
| [Windows RD で半角／全角が初回しか効かない](#ime) | 手動切り替え可。未解決 |
| [Windows RD で Enter 周辺の記号がずれる](#jis) | ThinkPad E14 で改善確認 |
| [画面ロック中に独立 Seat の IME がキーを返せない](#lock) | 未解決。物理画面のロック前後で比較 |
| [画面を外すと DMS が終了する](#dms) | 修正済み。物理画面のロック中に抜き差しして確認 |
| [VS Code や Edge が別のデスクトップに開く](#profile) | アプリの挙動。回避策あり |
| [4K で左右が複製される、帯状に崩れる](#scanout) | 症状ごとに切り分け |
| [Windows RD で映像が緑一色になる](#av1) | Intel Arc で回避確認 |

<a id="logout"></a>
## DMS からログアウトするとログイン画面に戻れない

作業を保存し、DMS のログアウトボタンの代わりに **手元のキーボードで Ctrl + Alt + Esc** を押します。Axial が通常の終了処理を行い、SDDM のログイン画面に戻れることを確認しています。RD クライアント内で同じキーを押すと、接続を保ったままクライアントが最小化されます。

DMS からセッション全体を終了した際に、`sddm-helper` も SIGTERM を受け、ログイン画面が再表示されないことがあります。再起動後は `journalctl -b -1 -u sddm` で、ログアウト時刻に `Signal received: SIGTERM` と `sddm-helper exited with 1` が続いているか確認できます。

<a id="dms-island"></a>
## DMS の Island 横の空白でクリックが通らない

DMS のバー設定で対象のバーを選び、**Scroll wheel → Scroll on empty strip** をオフにします。Island とウィジェットの間の空白をクリックすると、背後のウィンドウに届くようになります。

DMS 2.2.1 では空白でのスクロールを受け付けるために、透明な部分もバーの入力領域に含めます。オフにすると、その部分のホイール操作も背後のウィンドウに届きます。設定ファイルでは `~/.config/dms/settings.json` の `barConfigs` 内で対象のバーに `"islandScrollEmptyStrip": false` を指定します。

<a id="obs"></a>
## OBS が起動直後に終了する、画面取得の候補が出ない

OBS のログと同時刻の Axial のログを照合します。二つの症状は別々に発生します。

- **起動直後に終了**　OBS の `eglCreateWindowSurface failed` と Axial の `renderer memory allocation limit exceeded` が重なる場合、旧版では取り込み済みの DMA-BUF が Renderer の 1 GiB 枠を消費していました。修正版では[別枠で集計](../buffers.md#resource-limits)します。
- **画面取得の候補がない**　`Invalid binding of zwlr_screencopy_manager_v1 version 2` が出る場合、Portal が v1 の取得用接続に v2 を要求して切断されています。修正版では Portal が ext-image-copy-capture を使います。[画面共有の確認手順](sharing.md)も参照してください。

更新後は Axial にログインし直します。4K の DMA-BUF を 30 枚保持したヘッドレス環境で、OBS 33.0.3 の起動とモニター・ウィンドウ両方の候補表示を確認しました。

<a id="xwayland-output"></a>
## MCP の作業終了時に X11 アプリがまとめて落ちる

旧バージョンで Satellite を使用している場合だけが対象です。[内蔵 XWM](../xwayland.md) の場合はこの手順を省きます。

`finish`、タイムアウト、切断で一時 Viewport が消えるとき、`xwayland-satellite 0.8.3` は自分に公開されなかった出力の削除通知を受けて異常終了することがあります。同じ X サーバーを使うアプリは、MCP で起動していないものも接続を失います。修正までは [`--share-current` だけで既存画面を閲覧](viewport.md#axial-mcp)すると、一時画面を作らずに済みます。

次のログの時刻とアプリが落ちた時刻を照合します。

```sh
journalctl --user -b _COMM=xwayland-satell -g 'panicked at src/server/mod.rs:831:79'
```

[上流の修正 #560](https://github.com/Supreeeme/xwayland-satellite/pull/560) を含むパッケージを使ってください。未修正の環境では、次の手順で 0.8.3 にこの修正だけを適用できます。[ビルド依存関係](https://github.com/Supreeeme/xwayland-satellite/tree/v0.8.3#building) が必要です。Axial 起動時の `PATH` で `~/.local/bin` が `/usr/bin` より先にあり、同名のユーザー版がないことを確認してください。

```sh
git clone --branch v0.8.3 https://github.com/Supreeeme/xwayland-satellite.git
cd xwayland-satellite
git cherry-pick --no-commit 79aaba68930a674540f7deac8a5dd6106cf15dd7
cargo build --locked --release
install -Dm755 target/release/xwayland-satellite "$HOME/.local/bin/xwayland-satellite"
command -v xwayland-satellite
```

**作業を保存して Axial に再ログイン**します。起動中の Satellite を強制終了すると X11 アプリも切断されます。ユーザー版は同じ `PATH` の他のセッションでも優先されます。配布版に修正が入ったら、上の手順で置いた `~/.local/bin/xwayland-satellite` を削除して再ログインします。

<a id="electron-seat"></a>
## RD で Electron のウィンドウが見えても操作できない

修正前に Axial のヘッドレス環境で Electron 43 を Wayland で起動し、同じウィンドウを `seat0` と [予備 Seat](viewport.md#seat-の割り当て) の `reserved-1` から交互に操作しました。両方とも WM 上のフォーカスは移りましたが、アプリにクリック・スクロール・文字キーが届いたのは `seat0` だけでした。画面ロックや Windows クライアントがなくても再現します。

[Chromium の Wayland 実装](https://github.com/chromium/chromium/blob/main/ui/ozone/platform/wayland/host/wayland_seat.cc#L23-L41)は、接続ごとに最初に取得した Seat だけを使います。調査時はウィンドウを作った接続の `wl_seat` を確認します。別の接続が全 Seat を取得している場合もあります。

**操作を切り替えるには**、キーとボタンを離してから、使いたい Seat でウィンドウをクリックします。同じ接続のほかのウィンドウも一緒に切り替わります。ホバーだけでは切り替わりません。アプリ別の設定は不要です。[判定条件](../wayland.md#入力に使う-seat-が一つの接続)を参照してください。

Chromium では実機で、手元と RD の両 Seat から同じウィンドウを操作できることを確認しました。ヘッドレス環境の Electron 43 で両 Seat のクリック・スクロール・文字入力、ドラッグ中の切り替え拒否、予備 Seat 返却後の再操作を確認しました。ロック要求後は `seat0` の入力が拒否され、独立した Viewport の `reserved-1` からは同じウィンドウを操作できました。

<a id="gtk-clipboard"></a>
## Seat を替えると GTK 3 で貼り付けられない

**貼り付け先を Seat ごとに別プロセスで開いてください。** Wayland 版 GTK 3 のアプリで画像をコピーすると、別の Seat でコピーした文字を貼り付けても、同じプロセスのウィンドウでは前の画像を参照し続けることがあります。別プロセスなら、元の Seat に画像を残したまま文字を貼り付けられます。

GTK 3.24.52 は [ディスプレイごとにコピー元を一つ保持し](https://github.com/GNOME/gtk/blob/3.24.52/gdk/wayland/gdkselection-wayland.c#L1399-L1412)、自分がコピー元の間は[アプリ内でデータを読みます](https://github.com/GNOME/gtk/blob/3.24.52/gtk/gtkselection.c#L1157-L1204)。このときは貼り付け要求が Axial に届きません。コピー元を取り消すと元の Seat の画像も失われるため、Axial は Seat の切り替えだけでは取り消しません。

同じ Seat で X11 から Wayland にコピーした直後に貼り付ける場合、Axial は X11 の所有者変更を受け取ると、形式一覧の到着前でも通常のテキストの転送を開始できます。画像などの形式は一覧が届いてから使えます。

[単一 Seat 設定](settings.md#single-seat-apps)ではアプリに主 Seat だけが見えます。別の Seat からのコピーは主 Seat に転送されません。

<a id="ime"></a>
## Windows RD で半角／全角が初回しか効かない

**回避策**　Shell の入力メソッドメニューから Mozc と英数を選びます。ThinkPad E14 から Konsole を操作した例では、初回に 2 回切り替わり、以後はキーが効かなくなっても手動で切り替えられました。

**判別**　[DirectInput の日本語キーボード仕様](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee416757%28v%3Dvs.85%29)では、機器によってキーがトグル型として通知されます。1 回押すごとにオンとオフが交互に届くため、1 件の状態変化を 1 組の押下・解放として送ります。通常キーに同じ処理をすると二重入力になります。

専用の半角／全角キーが通常ボタンとして通知された場合も、押下時に 1 組を送り、後続の解放通知は消費します。解放が欠けても押しっぱなしになりません。ThinkPad での初回の二重切り替えは原因未確定です。物理ロックのないヘッドレス環境で予備 Seat に evdev 41 の押下・解放を直接 5 組送ると、Konsole で Fcitx5 が 5 回とも切り替わりました。Windows からの入力と物理ロック中の動作はこの試験の対象外です。

[RD の入力診断](remote-desktop.md#映像と入力の診断)で `kanji`、`keyboard_received`、`keyboard_down`、`keyboard` を確認します。ログ 1 行は 1 キーに対応しません。押して離す前後の累積値の差を比較します。

<a id="jis"></a>
## Windows RD で Enter 周辺の記号がずれる

日本語配列で P の右が `@` なのに括弧が入力される場合は、クライアントを更新します。DirectInput のバッファ位置は物理スキャンコードと一致しないことがあります。Axial は専有開始時に [DIPROP_SCANCODE](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee417908%28v%3Dvs.85%29) を取得し、接続先の XKB 配列で文字を決めます。

両端が日本語配列なら `@`、`[`、`:`、`]` を確認します。記号の入力と IME 切り替えは別々に判定します。[接続先のキーボード設定](settings.md#キーボードと日本語入力)

<a id="lock"></a>
## 画面ロック中に独立 Seat の IME がキーを返せない

同じ RD 接続で物理画面をロックする前後に、英数入力と日本語変換を試します。独立した Viewport の Seat でも、IME が使わなかったキーがアプリに届かない問題が残っています。Konsole で使う Fcitx5 の D-Bus 経路と Wayland の仮想キーボード経路は分けて確認してください。[画面ロックの対象](sharing.md#画面ロック)も参照してください。

<a id="dms"></a>
## 画面を外すと DMS が終了する

物理ロック中に DP-5 が出力一覧から外れた直後、Axial が公開する v1 の `zwlr_output_mode_v1` に対して DMS が v3 以降の `release` を送り、接続が切れました。ログでは `EOF` の前にある `invalid method 0 (since 1 < 3)` が手がかりです。出力が消えた原因は未確定です。

修正後は出力管理の v3 に対応し、テスト用の Wayland 接続で切断と再接続を繰り返しても Head と Mode を解放できます。実機でも物理画面のロック中に DP-5 を抜き差しして DMS が動作を続け、ロック解除と独立した RD 接続での操作ができることを確認しました。

**一時復旧**　DMS が終了済みなら、同じ Axial セッション内の端末で `dms run` を実行します。Shell の再起動では物理ロックは解除されません。ロック画面の復旧も未確認です。

<a id="profile"></a>
## VS Code や Edge が別のデスクトップに開く

同じプロファイルの既存プロセスへ新しいウィンドウの要求が渡ることがあります。表示先の手がかりは、そのプロセスが接続している Wayland サーバーです。Axial 内の端末から[別のプロファイルで起動](settings.md#vs-code-や-edge-が別のデスクトップに開く場合)して比較します。

<a id="scanout"></a>
## 4K で左右が複製される、帯状に崩れる

- **左半分が右にも出る**　NVIDIA 620.73.04 と 4K 2 台の構成では、30 Hz に下げると複製が消え、下部の縞は残りました。同じ出力で `--hz 30` と `--hz 60` を比較します。周波数だけでは DSC の有無を判定できません。状態を取得できなければ `Unknown` と記録します。
- **左上以外が崩れ、古い画面の断片が残る**　RTX 4070 SUPER では GPU 読み戻しが一致していても実表示が破損しました。GBM で表示用のメモリを確保し、Vulkan でそこへ描画する経路で改善しました。起動時の `GBM scanout` と[実画面のテスト](testing.md#4k-で画面が帯状に崩れる場合)を確認します。

<a id="av1"></a>
## Windows RD で映像が緑一色になる

Intel Arc の旧 Vulkan Video 経路では、復号完了でもコピー前の NV12 のサンプルがすべて 0 でした。Windows 版は現在 D3D11 Video を使用します。更新したクライアントで同じ解像度の [`--probe`](remote-desktop.md#映像と入力の診断) を実行し、`D3D11 AV1` の YUV・RGB の値域と実表示を確認します。

---

**追記するとき**　症状、環境・再現条件、判別方法、回避策と副作用、実機確認の有無を短く書きます。仮説には未確認と明記し、対応順や未完了作業は [TODO](../../../todo.md) で管理します。
