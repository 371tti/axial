# Wayland API と接続条件

[目次](../index.md)

利用する接続の `wl_registry.global` を読み、クライアントとサーバーの両方が扱える版で bind します。`wayland-info` が示すのはそのコマンド自身の接続です。たとえば通常の端末から実行しても Portal の画面取得権限は見えません。

[インターフェース対応表](protocols.md) · [入力と権限の実装](../development/wayland.md) · [登録処理](../../../crates/axial-wl/src/wayland.rs)

表の版は[標準ビルド](../../../packaging/cargo.py)の公開上限です。末尾の `_v1` などは名前の一部です。パッチなしの `cargo build` では `wl_compositor` が v6、`wl_fixes` が v1 になります。

[Surface とバッファ](#surface-とバッファ) · [Window とデスクトップ](#window-とデスクトップ) · [Seat と入力](#seat-と入力) · [出力・ロック・画面取得](#出力と画面取得) · [削除と上限](#削除と接続上限)

## Surface とバッファ

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_compositor` | 7 | v6 以降では作成時に倍率 1 と向き normal を推奨します。ズームと回転は出力側で適用します。v7 で本体を release しても作成済みの Surface と Region は有効です。 |
| `wl_subcompositor` | 1 | 同期した子の変更は親の更新時に適用します。 |
| `wl_shm` | 2 | ARGB8888・XRGB8888 に対応します。有効画素の上限は 1 画像 64 MiB、コピー待ちの合計で 128 MiB です。 |
| `wp_single_pixel_buffer_manager_v1` | 1 | 事前乗算 RGBA を BGRA8 の 1 画素に変換します。 |
| `wp_viewporter` | 1 | transform と scale の適用後に切り抜きます。入力も表示先の寸法で判定します。 |
| `zwp_linux_dmabuf_v1` | 6 / 3 | 有効かつ共有できる形式がある場合に公開します。単一 Plane の AR24・XR24 と通知した modifier に対応します。デバイス情報があれば v6 で feedback を提供し、なければ v3 を公開します。 |
| `wp_linux_drm_syncobj_manager_v1` | 1 | 対応 GPU でのみ使えます。非 NULL の DMA-BUF ごとに acquire と release の両方を設定してください。 |
| `wp_presentation` | 2 | 表示時刻または破棄を通知します。[フレーム通知](../development/frames.md)を参照してください。 |
| `wp_alpha_modifier_v1` | 1 | commit で確定します。縮小プレビューとクライアントカーソルにも適用します。 |
| `wp_content_type_manager_v1` | 1 | 種別を保持します。表示モードは変えません。 |
| `ext_background_effect_manager_v1`, `org_kde_kwin_blur_manager` | 1 | Headless または GPU 内コピー対応時に使えます。領域演算中に 256 矩形を超えると効果を省きます。KDE の null は全面を指します。blur の commit 後に Surface を commit し、unset で解除します。 |

v7 でバッファの使用終了を 1 回分追跡する例です。`get_release` は attach の前後どちらでも使えます。次の commit の最後の attach が NULL または新しい attach がない場合は `no_buffer` になります。

```text
surface.attach(buffer, 0, 0)
surface.damage_buffer(0, 0, width, height)
callback = surface.get_release()
surface.commit()
← callback.done(0)
```

同じ更新に対する複数の要求はそれぞれ 1 回ずつ完了します。同じ領域を複数回渡したら[すべての使用終了](../development/buffers.md)を待ってから書き換えてください。`frame` の完了は再利用の許可にはなりません。

## Window とデスクトップ

| Global | 版 | 条件と動作 |
|---|---|---|
| `xdg_wm_base` | 7 | 最大化・全画面・最小化に対応します。初回は画像なしで commit し、configure を ack してから画像を渡します。 |
| `zxdg_decoration_manager_v1`, `org_kde_kwin_server_decoration_manager` | 1 | `decorations: none` では xdg の ServerSide、KDE の None を通知し、枠は描きません。`client` ではアプリが装飾を描きます。 |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | 1 | プロセスをまたいで親子関係を設定できます。親の公開を解除すると複数の子との関係も解消します。 |
| `xdg_wm_dialog_v1` | 1 | 親を前面に出すときはモーダルな子を優先します。親への操作制限はアプリが行います。 |
| `xdg_activation_v1` | 1 | フォーカス中の入力シリアルを使います。トークンは 5 秒間、1 回だけ有効です。既にフォーカス中ならトークンを消費するだけでカメラを動かしません。 |
| `xdg_toplevel_icon_manager_v1` | 1 | 設定・解除は commit で反映します。設定後にアイコンを破棄しても名前と正方形 SHM の参照は保持します。先にバッファを破棄すると `no_buffer` になります。表示は Shell が決めます。 |
| `xdg_toplevel_tag_manager_v1` | 1 | タグと説明を保持しますが、配置には使いません。 |
| `xdg_system_bell_v1` | 1 | デスクトップ起動時に `/usr/bin/canberra-gtk-play` があれば使えます。再生は同時に 1 件で、間隔は最低 250 ms です。 |
| `zwlr_layer_shell_v1` | 5 | 通常接続でも使えます。パネルは出力に固定します。 |
| `ext_foreign_toplevel_list_v1` | 1 | 一般接続で一覧を取得できます。 |
| `zwlr_foreign_toplevel_manager_v1` | 1 | 認可された Shell だけが使えます。handle はマップ中のみ有効です。activate は操作元 Seat で復元し、前面に出します。v2 の全画面操作と v3 の親通知には未対応です。 |
| `xwayland_shell_v1` | 1 | Axial が起動した [Xwayland](../development/xwayland.md) だけが使えます。 |

Shell からの `activate` は未割り当て・ロック・Grab・排他的 Layer の対象 Seat では受理しません。受理すると Window の位置を保ち、必要な分だけカメラを動かします。最小化解除だけならフォーカスは変わりません。指定 Seat にその接続の機器がない場合に限り、その Shell の Layer で過去 5 秒間にクリックした Seat を一意に特定できれば、[その操作を一度だけ使います](../../../crates/axial-wl/src/wayland/activation.rs)。

## Seat と入力

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_seat` | 9 | キーボードとポインターに対応し、機器とシリアルは Seat ごとに分けます。touch とタブレットには未対応です。 |
| `wp_cursor_shape_manager_v1` | 2 | ポインターを内蔵の AOSP 形状に対応付けます。 |
| `wp_pointer_warp_v1` | 1 | 同じポインター・Surface の最新 enter シリアルが必要です。領域外・画面外への移動や、固定中・ロック対象 Seat での移動はできません。 |
| `zwp_pointer_constraints_v1` | 1 | 対象にポインター、ルートにキーボードフォーカスがあるときだけ矩形制約を適用します。複雑な領域と解除時の位置ヒントには未対応です。 |
| `zwp_relative_pointer_manager_v1` | 1 | 固定中も送信します。実マウスでは加速前後の値を、リモートでは両方に座標差を送ります。WM が消費した分は除きます。 |
| `zwp_pointer_gestures_v1` | 3 | 物理タッチパッドから 1 ポインターにつき同時に 1 操作を受け付けます。フォーカス移動・切断で中止します。 |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | 対象 Seat でフォーカス中のみ有効です。アプリのグローバル操作も抑止します。物理 VT 切替と物理 Seat の `Ctrl+Alt+Shift+Esc` は使えます。 |
| `zwp_text_input_manager_v3` | 1 | IME がなくても公開します。入力元 Seat の欄を有効にしてから確定してください。 |
| `zwp_input_method_manager_v2`, `zwp_virtual_keyboard_manager_v1` | 1 | IME の専用接続でのみ使えます。所有する Seat だけを公開します。 |
| `org_kde_kwin_keystate` | 4 | 認可された Shell に主 Seat の Caps・Num・Scroll Lock を通知します。 |
| `wl_data_device_manager`, `zwp_primary_selection_device_manager_v1` | 3 / 1 | クリップボードと主選択は Seat ごとに独立しています。 |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | 1 / 2 | 認可された Shell と `clipboard_helpers` が使えます。標準ビルドでは古い Offer の蓄積を防ぐため、`dms` に限り ext の主選択を無効にします。 |
| `xdg_toplevel_drag_manager_v1` | 1 | ドラッグ中の Window はその Seat のドロップ先から除外します。 |

**タブの切り離し**では未使用のデータソースを予約してから `wl_data_device.start_drag` を送ります。既存窓は開始前、新しい窓は開始後にも attach できます。アンマップすると解除されます。背景へのドロップでも移動は完了し、`dnd_drop_performed` の後の `cancelled` はデータ転送だけの中止を示します。`cancelled` だけなら操作を中断し、タブを戻してください。

## 出力と画面取得

通常ソケットの取得権限は `--screencopy` 有効時に [接続元の実行ファイル](../../../crates/axial-wl/src/wayland/screencopy.rs)で判定します。表の Portal は `/usr/lib/xdg-desktop-portal-wlr` を指します。単一 Viewport 専用接続は [Control](control.md) の取得経路を使います。

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_output`, `zxdg_output_manager_v1` | 4 / 3 | 通常接続にはデスクトップ出力を、取得用接続には許可された出力だけを公開します。 |
| `kde_output_order_v1`, `kde_primary_output_v1` | 1 / 2 | 接続中の実画面を登録順に、続いて仮想出力を ID 順に並べます。先頭が主画面です。取得専用の接続には公開しません。 |
| `ext_workspace_manager_v1` | 1 | 全デスクトップ出力を 1 グループにまとめます。共有 World は常にアクティブな読み取り専用 Workspace です。 |
| `zwlr_output_manager_v1` | 3 | [実画面](../development/outputs.md)の位置と 90 度単位の回転を設定できます。Headless と取得用接続には公開しません。 |
| `ext_idle_notifier_v1`, `org_kde_kwin_idle` | 2 / 1 | Seat ごとに判定します。KDE の疑似操作は対象タイマーだけを更新します。 |
| `zwp_idle_inhibit_manager_v1` | 1 | Surface が見えている間だけ有効です。入力限定タイマーと手動ロックは抑止しません。 |
| `ext_session_lock_manager_v1` | 1 | 通常接続でのみ使えます。物理画面とそれに属する Seat をロックします。独立 Viewport と個別 Window の取得は続きます。 |
| `ext_output_image_capture_source_manager_v1`, `ext_image_copy_capture_manager_v1` | 1 | 許可済み Portal と単一 Viewport 専用接続で使えます。 |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | 許可済み Portal だけが使えます。 |
| `zwlr_screencopy_manager_v1` | 1 | 単一 Viewport 専用接続、または `--screencopy` 有効時の `/usr/bin/grim`（物理のみ）で使えます。全体または指定矩形と重なる領域を XRGB8888 SHM に取得します。 |

[画面共有](../integrations/sharing.md)で ext を使う場合、取得元と同寸の XRGB8888 SHM または通知された modifier の XRGB8888 DMA-BUF を渡します。`paint_cursors` でカーソルも合成します。

カーソルを別送するには `create_pointer_cursor_session(source, pointer)` で出入りと位置を追います。`get_capture_session` は 1 回限りで、重複すると `duplicate_session` になります。画像は ARGB8888 SHM で受け取り、`hotspot` は次の `ready` の画像に使います。移動だけなら画像の更新はありません。取得元が消えると画像セッションに `stopped` が届きます。

## 削除と接続上限

`wl_fixes` v2 を bind したら、出力を bind していなくても `global_remove` ごとに `ack_global_remove(registry, name)` を 1 回返してください。重複や組の不一致は `invalid_ack_remove` になります。複数レジストリで同じ名前を受け取ったらそれぞれに返してください。

1 接続で要求をまとめて処理した後、生存オブジェクト 4,096 個またはそのうち `wl_callback` 64 個を超えると `wl_display.error` で切断されます。サーバー生成の Offer も含み、`frame` と `get_release` は同じ枠を使います。標準ビルドでは削除応答待ちと猶予中の組も別途合計 4,096 組までで、超過すると `no_memory` になります。

[設定画面専用の `axial_settings_v1`](protocols.md#axial-settings-v1) v3 は一般接続には公開しません。[設定の試用と記録](../development/architecture.md)を参照してください。
