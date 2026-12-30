# Wayland API と接続条件

[English](../../en/api/wayland.md) · [目次](../index.md)

利用する接続の `wl_registry.global` を読み、クライアントとサーバーの両方が扱える版で bind する。`wayland-info` が示すのはそのコマンド自身の接続。たとえば通常の端末から実行しても Portal の画面取得権限は見えない。

[全インターフェース・要求・イベントと未対応一覧](protocols.md) · [入力と権限の実装](../development/wayland.md) · [登録処理](../../../crates/axial-wl/src/wayland.rs)

表の版は[標準ビルド](../../../packaging/cargo.py)の公開上限。末尾の `_v1` などは名前の一部。パッチなしの `cargo build` では `wl_compositor` が v6、`wl_fixes` が v1 になる。

[Surface とバッファ](#surface-とバッファ) · [Window とデスクトップ](#window-とデスクトップ) · [Seat と入力](#seat-と入力) · [出力・ロック・画面取得](#出力と画面取得) · [削除と上限](#削除と接続上限)

## Surface とバッファ

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_compositor` | 7 | v6 から作成時に倍率 1 と向き normal を推奨。ズームと回転は出力側で適用。v7 で本体を release しても作成済みの Surface と Region は有効。 |
| `wl_subcompositor` | 1 | 同期した子は親の更新で適用。 |
| `wl_shm` | 2 | ARGB8888・XRGB8888。有効画素は 1 画像 64 MiB、コピー待ち合計 128 MiB。 |
| `wp_single_pixel_buffer_manager_v1` | 1 | 事前乗算 RGBA を BGRA8 の 1 画素に変換。 |
| `wp_viewporter` | 1 | transform と scale 適用後に切り抜く。表示先の寸法で入力も判定。 |
| `zwp_linux_dmabuf_v1` | 6 / 3 | 有効かつ共有形式がある場合。単一 Plane の AR24・XR24 と通知した modifier。デバイス情報があれば v6 で feedback を提供、なければ v3。 |
| `wp_linux_drm_syncobj_manager_v1` | 1 | 対応 GPU のみ。非 NULL の DMA-BUF ごとに acquire と release の両方を設定。 |
| `wp_presentation` | 2 | 表示時刻または破棄を通知。[フレーム通知](../development/frames.md)を参照。 |
| `wp_alpha_modifier_v1` | 1 | commit で確定。縮小プレビューとクライアントカーソルにも適用。 |
| `wp_content_type_manager_v1` | 1 | 種別を保持。表示モードは変えない。 |
| `ext_background_effect_manager_v1`, `org_kde_kwin_blur_manager` | 1 | Headless または GPU 内コピー対応時。領域演算中に 256 矩形を超えると省略。KDE の null は全面。blur の commit 後に Surface を commit し、unset で解除。 |

v7 で 1 回の使用終了を追う例。`get_release` は attach の前後どちらでもよい。次の commit の最後の attach が NULL または新しい attach がない場合は `no_buffer` になる。

```text
surface.attach(buffer, 0, 0)
surface.damage_buffer(0, 0, width, height)
callback = surface.get_release()
surface.commit()
← callback.done(0)
```

同じ更新に対する複数の要求は各 1 回完了する。同じ領域を複数回渡したら[すべての使用終了](../development/buffers.md)を待って書き換える。`frame` の完了は再利用の許可にならない。

## Window とデスクトップ

| Global | 版 | 条件と動作 |
|---|---|---|
| `xdg_wm_base` | 7 | 最大化・全画面・最小化。初回は画像なしで commit し、configure を ack してから画像を渡す。 |
| `zxdg_decoration_manager_v1`, `org_kde_kwin_server_decoration_manager` | 1 | `decorations: none` は xdg の ServerSide、KDE の None を通知。枠は描かない。`client` はアプリ側装飾。 |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | 1 | プロセスをまたぐ親子関係。親の公開解除で複数の子との関係を解消。 |
| `xdg_wm_dialog_v1` | 1 | 親の前面化時はモーダルな子を優先。親への操作制限はアプリが行う。 |
| `xdg_activation_v1` | 1 | フォーカス中の入力シリアルを使う。トークンは 5 秒間、1 回限り。既にフォーカス中なら消費だけでカメラを動かさない。 |
| `xdg_toplevel_icon_manager_v1` | 1 | 設定・解除は commit で反映。設定後にアイコンを破棄しても名前と正方形 SHM の参照を保持。先にバッファを破棄すると `no_buffer`。表示は Shell が決める。 |
| `xdg_toplevel_tag_manager_v1` | 1 | タグと説明を保持。配置には未使用。 |
| `xdg_system_bell_v1` | 1 | デスクトップ起動時に `/usr/bin/canberra-gtk-play` がある場合。再生は同時に 1 件、間隔は最低 250 ms。 |
| `zwlr_layer_shell_v1` | 5 | 通常接続も利用可。パネルは出力に固定。 |
| `ext_foreign_toplevel_list_v1` | 1 | 一般接続で一覧を取得できる。 |
| `zwlr_foreign_toplevel_manager_v1` | 1 | 認可された Shell のみ。handle はマップ中有効。activate は操作元 Seat で復元・前面化。v2 の全画面操作、v3 の親通知は未対応。 |
| `xwayland_shell_v1` | 1 | Axial が起動した [Xwayland](../development/xwayland.md) のみ。 |

Shell からの `activate` は未割り当て・ロック・Grab・排他的 Layer の対象 Seat では受理しない。受理すると Window の位置を保ち、必要な分だけカメラを動かす。最小化解除だけならフォーカスは変わらない。指定 Seat にその接続の機器がない場合に限り、その Shell の Layer で過去 5 秒間にクリックした Seat を一意に特定できれば、[その操作を一度だけ使う](../../../crates/axial-wl/src/wayland/activation.rs)。

## Seat と入力

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_seat` | 9 | キーボードとポインター。touch・タブレットなし。各 Seat の機器とシリアルを分ける。 |
| `wp_cursor_shape_manager_v1` | 2 | ポインター用。内蔵 AOSP 形状に対応付ける。 |
| `wp_pointer_warp_v1` | 1 | 同じポインター・Surface の最新 enter シリアルが必要。領域外、画面外、固定中、ロック対象 Seat は移動不可。 |
| `zwp_pointer_constraints_v1` | 1 | 対象にポインター、ルートにキーボードフォーカスがある時だけ矩形制約を適用。複雑な領域・解除時の位置ヒントは未対応。 |
| `zwp_relative_pointer_manager_v1` | 1 | 固定中も送信。実マウスは加速前後、リモートは両方に座標差。WM 消費分は除く。 |
| `zwp_pointer_gestures_v1` | 3 | 物理タッチパッドから 1 ポインターにつき同時に 1 操作。フォーカス移動・切断で中止。 |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | 対象 Seat でフォーカス中のみ。アプリのグローバル操作も抑止。物理 VT 切替と主 Seat の `Ctrl+Alt+Shift+Esc` は残る。 |
| `zwp_text_input_manager_v3` | 1 | IME 不在でも公開。入力元 Seat の欄を有効化してから確定する。 |
| `zwp_input_method_manager_v2`, `zwp_virtual_keyboard_manager_v1` | 1 | IME の専用接続のみ。所有 Seat だけを公開。 |
| `org_kde_kwin_keystate` | 4 | 認可された Shell に主 Seat の Caps・Num・Scroll Lock を通知。 |
| `wl_data_device_manager`, `zwp_primary_selection_device_manager_v1` | 3 / 1 | クリップボードと主選択は Seat ごとに独立。 |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | 1 / 2 | 認可された Shell と `clipboard_helpers`。標準ビルドで `dms` に限り、古い Offer の蓄積を防ぐため ext の主選択を無効化。 |
| `xdg_toplevel_drag_manager_v1` | 1 | ドラッグ中の Window はその Seat のドロップ先から除外。 |

**タブの切り離し**では未使用のデータソースを予約してから `wl_data_device.start_drag` を送る。既存窓は開始前、新しい窓は開始後にも attach できる。アンマップすると解除される。背景へのドロップでも移動は完了し、`dnd_drop_performed` の後の `cancelled` はデータ転送だけの中止を示す。`cancelled` だけなら操作を中断しタブを戻す。

## 出力と画面取得

通常ソケットの取得権限は `--screencopy` 有効時に [接続元の実行ファイル](../../../crates/axial-wl/src/wayland/screencopy.rs)で判定する。表の Portal は `/usr/lib/xdg-desktop-portal-wlr`。単一 Viewport 専用接続は [Control](control.md) の取得経路を使う。

| Global | 版 | 条件と動作 |
|---|---|---|
| `wl_output`, `zxdg_output_manager_v1` | 4 / 3 | 通常接続はデスクトップ出力、取得用接続は許可された出力に限定。 |
| `kde_output_order_v1`, `kde_primary_output_v1` | 1 / 2 | 接続中の実画面を登録順、次に仮想出力を ID 順。先頭が主画面。取得専用には非公開。 |
| `ext_workspace_manager_v1` | 1 | 全デスクトップ出力が 1 グループ。共有 World は常にアクティブな読み取り専用 Workspace。 |
| `zwlr_output_manager_v1` | 3 | [実画面](../development/outputs.md)の位置と 90 度単位の回転。Headless と取得用接続には非公開。 |
| `ext_idle_notifier_v1`, `org_kde_kwin_idle` | 2 / 1 | Seat ごとに判定。KDE の疑似操作は対象タイマーだけを更新。 |
| `zwp_idle_inhibit_manager_v1` | 1 | Surface が見えている間だけ有効。入力限定タイマーと手動ロックは抑止しない。 |
| `ext_session_lock_manager_v1` | 1 | 通常接続のみ。物理画面とそれに属する Seat をロック。独立 Viewport と個別 Window の取得は継続。 |
| `ext_output_image_capture_source_manager_v1`, `ext_image_copy_capture_manager_v1` | 1 | 許可済み Portal と単一 Viewport 専用接続。 |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | 許可済み Portal のみ。 |
| `zwlr_screencopy_manager_v1` | 1 | 単一 Viewport 専用接続、または `--screencopy` 有効時の `/usr/bin/grim`（物理のみ）。全体または指定矩形と重なる領域を XRGB8888 SHM へ。 |

[画面共有](../integrations/sharing.md)で ext を使う場合、取得元と同寸の XRGB8888 SHM または通知された modifier の XRGB8888 DMA-BUF を渡す。`paint_cursors` でカーソルも合成する。

カーソルを別送するには `create_pointer_cursor_session(source, pointer)` で出入りと位置を追う。`get_capture_session` は 1 回限りで、重複は `duplicate_session`。画像は ARGB8888 SHM で受け取り、`hotspot` は次の `ready` の画像に使う。移動だけなら画像の更新はない。取得元が消えると画像セッションに `stopped` が届く。

## 削除と接続上限

`wl_fixes` v2 を bind したら、出力を bind していなくても `global_remove` ごとに `ack_global_remove(registry, name)` を 1 回返す。重複や組の不一致は `invalid_ack_remove`。複数レジストリで同じ名前を受け取ったらそれぞれに返す。

1 接続で要求をまとめて処理した後、生存オブジェクト 4,096 個またはそのうち `wl_callback` 64 個を超えると `wl_display.error` で切断される。サーバー生成の Offer も含み、`frame` と `get_release` は同じ枠を使う。標準ビルドでは削除応答待ちと猶予中の組も別途合計 4,096 組までで、超過は `no_memory`。

[設定画面専用の `axial_settings_v1`](protocols.md#axial-settings-v1) v3 は一般接続に公開しない。[設定の試用と記録](../development/architecture.md)を参照。
