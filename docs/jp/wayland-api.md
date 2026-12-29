# Wayland API 対応チェックリスト

[English](../en/wayland-api.md)

Axial が扱う Wayland の通信インターフェースを、仕様の XML ごとに整理した。

<a id="対応順"></a>
[利用ガイド](guide.md) · [設計仕様](architecture.md) · [タスク一覧](../../todo.md#対応順)

- `[x]` Axial または委譲先が機能を提供する。公開条件や制限は各節に記載。全バージョン・全要求の適合試験を意味しない。
- `[ ]` 未実装、非公開、または実用可能な処理を確認できない。旧仕様や対象外の機能も含む。

各節の「要求とイベント」は仕様上の全メッセージ名。要求はクライアントから、イベントはコンポジタから送る。オブジェクトの生成元が同じでも、機能の提供状況は個別に判定する。

## 用途から探す

| 用途 | プロトコル |
|---|---|
| ウィンドウとパネル | [xdg-shell](#xdg-shell) · [タブの切り離し](#xdg-toplevel-drag-v1) · [起動とフォーカス](#xdg-activation-v1) · [一覧と操作](#wlr-foreign-toplevel-management-unstable-v1) · [Layer Shell](#wlr-layer-shell-unstable-v1) |
| X11 とキー操作 | [Xwayland 専用](#xwayland-shell-v1) · [ショートカットの抑止](#keyboard-shortcuts-inhibit-unstable-v1) · [キー記録](#axial-settings-v1) · [アプリの登録](guide/settings.md#アプリのグローバルショートカット) |
| ポインター | [形状](#cursor-shape-v1) · [相対移動](#relative-pointer-unstable-v1) · [移動制限](#pointer-constraints-unstable-v1) |
| 文字入力とクリップボード | [テキスト入力](#text-input-unstable-v3) · [IME](#input-method-unstable-v2) · [ext-data-control](#ext-data-control-v1) · [wlr-data-control](#wlr-data-control-unstable-v1) |
| 表示と同期 | [出力配置](#wlr-output-management-unstable-v1) · [DMA-BUF](#linux-dmabuf-v1) · [Explicit Sync](#linux-drm-syncobj-v1) · [表示時刻](#presentation-time) |
| 画面共有 | [取得元](#ext-image-capture-source-v1) · [画像コピー](#ext-image-copy-capture-v1) · [wlr-screencopy](#wlr-screencopy-unstable-v1) |

## 索引

外部プロトコルの XML 108 ファイルを集計すると、重複を除いて **135 / 277 種類**のインターフェースに対応している。下表は同じ識別子を XML ごとに数える。[Axial の設定用プロトコル](#axial-settings-v1) は別枠で扱う。

| 分類 | XML 数 | 対応行 / 全行 |
|---|---:|---:|
| [Core](#core) | 1 | 20 / 23 |
| [Stable](#stable) | 5 | 12 / 21 |
| [Staging](#staging) | 31 | 46 / 76 |
| [Unstable](#unstable) | 22 | 30 / 69 |
| [wlroots](#wlroots) | 10 | 15 / 25 |
| [Misc](#misc) | 4 | 8 / 12 |
| [Experimental](#experimental) | 2 | 0 / 7 |
| [KDE Plasma](#kde-plasma) | 30 | 9 / 56 |
| [DRM と EGLStream](#drm-と-eglstream) | 3 | 0 / 4 |

## 対象と判定根拠

[Wayland Core](https://wayland.freedesktop.org/docs/html/apa.html) 1.26.0 と [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) 1.50 の stable・staging・unstable を全件収録。追加で [wayland-rs](https://github.com/Smithay/wayland-rs) の wlr・misc・plasma 各 0.3.12、experimental 20250721.0.1、開発環境の `/usr/share/wayland-eglstream` の XML を収録した。上記以外の独自拡張、言語別のライブラリ関数、Axial の制御ソケットは対象外。

対応表は [通常のビルド](../../packaging/cargo.py) を対象とする。`packaging/cargo.py` でビルドすると `wl_compositor` v7 と `wl_fixes` v2 を公開する。パッチを適用せずに `cargo build` を直接実行した場合はそれぞれ v6 と v1 になる。

各表の「XML 版」は参照仕様の上限。接続ごとの公開版は `wl_registry.global` や `wayland-info` で確認できる。通常のビルドで Headless の一般接続に公開するグローバルのうち、参照仕様より版が低いものを下表に示す。

| グローバル | 公開版 | XML 版 |
|---|---:|---:|
| `wl_shm` | 2 | 3 |
| `wl_data_device_manager` | 3 | 4 |
| `wl_seat` | 9 | 11 |
| `wp_presentation` | 2 | 3 |
| `zwp_text_input_manager_v3` | 1 | 2 |
| `zxdg_decoration_manager_v1` | 1 | 2 |

[Shell](#wlr-foreign-toplevel-management-unstable-v1)、[IME](#input-method-unstable-v2)、[画面取得](#ext-image-capture-source-v1)、[Xwayland](#xwayland-shell-v1) など、接続先を限定した機能は各節に公開条件を記す。[実画面の出力管理](#wlr-output-management-unstable-v1) は Headless では公開しない。

実装箇所は [初期化・委譲](../../crates/axial-wl/src/wayland.rs)、[装飾の交渉](../../crates/axial-wl/src/wayland/decoration.rs)、[SHM](../../crates/axial-wl/src/wayland/shm.rs)、[IME](../../crates/axial-wl/src/wayland/ime.rs)、[画面共有と出力](../../crates/axial-wl/src/wayland/screencopy.rs)、[ウィンドウ管理](../../crates/axial-wl/src/wayland/toplevel_list.rs)。小数倍率、FIFO、Commit Timing、旧同期プロトコルは[対象外](architecture.md#非対応非導入事項)。[DRM syncobj](#linux-drm-syncobj-v1) は対応 GPU で公開。[表示時刻通知](frames.md#presentation-feedback)は物理出力では PageFlip 時刻を使う。

## Core

### wayland

- [x] `wl_display` 接続の起点。同期要求やプロトコルエラーを扱う。
- [x] `wl_registry` 利用できるグローバルを列挙し、必要なバージョンで接続する。
- [x] `wl_callback` 同期の完了、次の描画タイミング、バッファの利用終了を要求ごとに一度通知する。
- [x] `wl_compositor` 描画面と領域を作る。v7 の `release` 後も作成済みの描画面と領域を使える。
- [x] `wl_shm_pool` 共有メモリの領域を確保・拡張し、複数のバッファを切り出す。
- [x] `wl_shm` ファイル記述子から共有メモリプールを作り、対応画素形式を通知する。
- [x] `wl_buffer` 描画面に渡す画像を表し、再利用可能になったことを通知する。
- [x] `wl_data_offer` 受け取れる MIME 型を列挙し、選んだ形式のデータを読み出す。
- [x] `wl_data_source` コピーやドラッグで転送するデータを提供する。
- [x] `wl_data_device` Seat ごとのクリップボードとドラッグ＆ドロップを扱う。
- [x] `wl_data_device_manager` データ転送の送信元と Seat ごとの受信窓口を作る。
- [ ] `wl_shell` 旧式のデスクトップウィンドウを作る。現在は xdg-shell を使用。
- [ ] `wl_shell_surface` 旧式ウィンドウの移動、サイズ、タイトルを管理する。
- [x] `wl_surface` 画像や変更領域、入力領域を設定し、まとめて反映する。v6 以降では作成時に推奨倍率と向きを通知する。v7 の `get_release` で [Commit ごとの解放通知](buffers.md#commit-ごとの解放通知) を要求できる。
- [x] `wl_seat` キーボードやポインターなどを入力単位にまとめる。
- [x] `wl_pointer` ポインターの移動、ボタン、スクロール、カーソルを扱う。
- [x] `wl_keyboard` キーマップ、フォーカス、修飾キー、キー入力を通知する。
- [ ] `wl_touch` 複数の指による接触、移動、離脱を通知する。Axial は touch 能力を公開していない。
- [x] `wl_output` 出力のモード、位置、向き、スケールなどを通知する。
- [x] `wl_region` 矩形の追加と除去で入力領域や不透明領域を定義する。
- [x] `wl_subcompositor` 描画面を別の描画面の子にする。
- [x] `wl_subsurface` 子の位置、重なり順、親との更新同期を設定する。
- [x] `wl_fixes` v1 の `destroy_registry` でレジストリを解放する。v2 では [グローバルの削除](wayland.md#グローバルの削除) を通知されたレジストリごとに `ack_global_remove` を返す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_display` | 1 | `sync`、`get_registry` | `error`、`delete_id` |
| `wl_registry` | 1 | `bind` | `global`、`global_remove` |
| `wl_callback` | 1 | — | `done` |
| `wl_compositor` | 7 | `create_surface`、`create_region`、`release` | — |
| `wl_shm_pool` | 3 | `create_buffer`、`destroy`、`resize` | — |
| `wl_shm` | 3 | `create_pool`、`release` | `format` |
| `wl_buffer` | 1 | `destroy` | `release` |
| `wl_data_offer` | 4 | `accept`、`receive`、`destroy`、`finish`、`set_actions` | `offer`、`source_actions`、`action` |
| `wl_data_source` | 4 | `offer`、`destroy`、`set_actions` | `target`、`send`、`cancelled`、`dnd_drop_performed`、`dnd_finished`、`action` |
| `wl_data_device` | 4 | `start_drag`、`set_selection`、`release` | `data_offer`、`enter`、`leave`、`motion`、`drop`、`selection` |
| `wl_data_device_manager` | 4 | `create_data_source`、`get_data_device`、`release` | — |
| `wl_shell` | 1 | `get_shell_surface` | — |
| `wl_shell_surface` | 1 | `pong`、`move`、`resize`、`set_toplevel`、`set_transient`、`set_fullscreen`、`set_popup`、`set_maximized`、`set_title`、`set_class` | `ping`、`configure`、`popup_done` |
| `wl_surface` | 7 | `destroy`、`attach`、`damage`、`frame`、`set_opaque_region`、`set_input_region`、`commit`、`set_buffer_transform`、`set_buffer_scale`、`damage_buffer`、`offset`、`get_release` | `enter`、`leave`、`preferred_buffer_scale`、`preferred_buffer_transform` |
| `wl_seat` | 11 | `get_pointer`、`get_keyboard`、`get_touch`、`release` | `capabilities`、`name` |
| `wl_pointer` | 11 | `set_cursor`、`release` | `enter`、`leave`、`motion`、`button`、`axis`、`frame`、`axis_source`、`axis_stop`、`axis_discrete`、`axis_value120`、`axis_relative_direction`、`warp` |
| `wl_keyboard` | 11 | `release` | `keymap`、`enter`、`leave`、`key`、`modifiers`、`repeat_info` |
| `wl_touch` | 11 | `release` | `down`、`up`、`motion`、`frame`、`cancel`、`shape`、`orientation` |
| `wl_output` | 4 | `release` | `geometry`、`mode`、`done`、`scale`、`name`、`description` |
| `wl_region` | 7 | `destroy`、`add`、`subtract` | — |
| `wl_subcompositor` | 1 | `destroy`、`get_subsurface` | — |
| `wl_subsurface` | 1 | `destroy`、`set_position`、`place_above`、`place_below`、`set_sync`、`set_desync` | — |
| `wl_fixes` | 2 | `destroy`、`destroy_registry`、`ack_global_remove` | — |

</details>

## Stable

### linux-dmabuf-v1

GPU と共有形式が対応し、DMA-BUF を有効化した場合に公開。

- [x] `zwp_linux_dmabuf_v1` DMA-BUF を Wayland の画像バッファとして取り込む。
- [x] `zwp_linux_buffer_params_v1` プレーンの FD、オフセット、ストライド、modifier を指定する。
- [x] `zwp_linux_dmabuf_feedback_v1` 推奨 GPU と画素形式・modifier の組を通知する。フィードバック対応経路のみ。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_linux_dmabuf_v1` | 6 | `destroy`、`create_params`、`get_default_feedback`、`get_surface_feedback` | `format`、`modifier` |
| `zwp_linux_buffer_params_v1` | 6 | `destroy`、`add`、`create`、`create_immed`、`set_sampling_device` | `created`、`failed` |
| `zwp_linux_dmabuf_feedback_v1` | 6 | `destroy` | `done`、`format_table`、`main_device`、`tranche_done`、`tranche_target_device`、`tranche_formats`、`tranche_flags` |

</details>

### presentation-time

- [x] `wp_presentation` (v2) 実際に表示された時刻の通知を描画面ごとに要求する。
- [x] `wp_presentation_feedback` (v2) 更新が表示された時刻や、表示されず破棄されたことを通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_presentation` | 3 | `destroy`、`feedback` | `clock_id` |
| `wp_presentation_feedback` | 3 | — | `sync_output`、`presented`、`discarded` |

</details>

### tablet-v2

- [ ] `zwp_tablet_manager_v2` Seat ごとのペンタブレット入力を取得する。
- [ ] `zwp_tablet_seat_v2` ペン、タブレット、パッドの追加を通知する。
- [ ] `zwp_tablet_tool_v2` ペンの位置、筆圧、傾き、接触を通知する。
- [ ] `zwp_tablet_v2` タブレット本体の名前や製品情報を通知する。
- [ ] `zwp_tablet_pad_ring_v2` パッドのリング操作を通知する。
- [ ] `zwp_tablet_pad_strip_v2` パッドの帯状センサーの操作を通知する。
- [ ] `zwp_tablet_pad_group_v2` 同じモードで動くボタンや操作部品をグループ化する。
- [ ] `zwp_tablet_pad_v2` パッド上のボタンや操作部品を管理する。
- [ ] `zwp_tablet_pad_dial_v2` パッドのダイヤルの回転量を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_tablet_manager_v2` | 2 | `get_tablet_seat`、`destroy` | — |
| `zwp_tablet_seat_v2` | 2 | `destroy` | `tablet_added`、`tool_added`、`pad_added` |
| `zwp_tablet_tool_v2` | 2 | `set_cursor`、`destroy` | `type`、`hardware_serial`、`hardware_id_wacom`、`capability`、`done`、`removed`、`proximity_in`、`proximity_out`、`down`、`up`、`motion`、`pressure`、`distance`、`tilt`、`rotation`、`slider`、`wheel`、`button`、`frame` |
| `zwp_tablet_v2` | 2 | `destroy` | `name`、`id`、`path`、`done`、`removed`、`bustype` |
| `zwp_tablet_pad_ring_v2` | 2 | `set_feedback`、`destroy` | `source`、`angle`、`stop`、`frame` |
| `zwp_tablet_pad_strip_v2` | 2 | `set_feedback`、`destroy` | `source`、`position`、`stop`、`frame` |
| `zwp_tablet_pad_group_v2` | 2 | `destroy` | `buttons`、`ring`、`strip`、`modes`、`done`、`mode_switch`、`dial` |
| `zwp_tablet_pad_v2` | 2 | `set_feedback`、`destroy` | `group`、`path`、`buttons`、`done`、`button`、`enter`、`leave`、`removed` |
| `zwp_tablet_pad_dial_v2` | 2 | `set_feedback`、`destroy` | `delta`、`frame` |

</details>

### viewporter

- [x] `wp_viewporter` 描画面に切り抜き・拡縮機能を追加する。
- [x] `wp_viewport` 表示する画像範囲と表示先のサイズを指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_viewporter` | 1 | `destroy`、`get_viewport` | — |
| `wp_viewport` | 1 | `destroy`、`set_source`、`set_destination` | — |

</details>

### xdg-shell

- [x] `xdg_wm_base` 通常のウィンドウやポップアップを作る起点。Headless の通常接続で v7 を確認。
- [x] `xdg_positioner` 親を基準にポップアップを配置し、画面端での調整方法を指定する。
- [x] `xdg_surface` ウィンドウの表示領域を指定し、構成変更を確認する。
- [x] `xdg_toplevel` 通常のウィンドウのタイトル、サイズ、状態、移動要求を扱う。
- [x] `xdg_popup` メニューなど親に付随する一時的なウィンドウを表示する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_wm_base` | 7 | `destroy`、`create_positioner`、`get_xdg_surface`、`pong` | `ping` |
| `xdg_positioner` | 7 | `destroy`、`set_size`、`set_anchor_rect`、`set_anchor`、`set_gravity`、`set_constraint_adjustment`、`set_offset`、`set_reactive`、`set_parent_size`、`set_parent_configure` | — |
| `xdg_surface` | 7 | `destroy`、`get_toplevel`、`get_popup`、`set_window_geometry`、`ack_configure` | `configure` |
| `xdg_toplevel` | 7 | `destroy`、`set_parent`、`set_title`、`set_app_id`、`show_window_menu`、`move`、`resize`、`set_max_size`、`set_min_size`、`set_maximized`、`unset_maximized`、`set_fullscreen`、`unset_fullscreen`、`set_minimized` | `configure`、`close`、`configure_bounds`、`wm_capabilities` |
| `xdg_popup` | 7 | `destroy`、`grab`、`reposition` | `configure`、`popup_done`、`repositioned` |

</details>

## Staging

### alpha-modifier-v1

倍率は Surface ごとに commit で確定。通常描画、縮小プレビュー、クライアントのカーソルに反映する。

- [x] `wp_alpha_modifier_v1` 描画面ごとに不透明度を指定するためのオブジェクトを作る。
- [x] `wp_alpha_modifier_surface_v1` 個々のサーフェスに適用する不透明度を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_alpha_modifier_v1` | 1 | `destroy`、`get_surface` | — |
| `wp_alpha_modifier_surface_v1` | 1 | `destroy`、`set_multiplier` | — |

</details>

### color-management-v1

- [ ] `wp_color_manager_v1` 色管理機能と色記述の作成を提供する。
- [ ] `wp_color_management_output_v1` 出力デバイスの色特性をクライアントに通知する。
- [ ] `wp_color_management_surface_v1` サーフェスの色空間や色管理設定を指定する。
- [ ] `wp_color_management_surface_feedback_v1` サーフェスに適した色記述をクライアントへ通知する。
- [ ] `wp_image_description_creator_icc_v1` ICCプロファイルから色記述を作成する。
- [ ] `wp_image_description_creator_params_v1` 色特性のパラメーターを指定して色記述を作成する。
- [ ] `wp_image_description_v1` 画像の色特性を表す色記述。
- [ ] `wp_image_description_info_v1` 色記述の詳細情報を取得する。
- [ ] `wp_image_description_reference_v1` 既存の色記述を参照し、再利用する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_color_manager_v1` | 3 | `destroy`、`get_output`、`get_surface`、`get_surface_feedback`、`create_icc_creator`、`create_parametric_creator`、`create_windows_scrgb`、`get_image_description`、`create_windows_bt2100` | `supported_intent`、`supported_feature`、`supported_tf_named`、`supported_primaries_named`、`done` |
| `wp_color_management_output_v1` | 3 | `destroy`、`get_image_description` | `image_description_changed` |
| `wp_color_management_surface_v1` | 3 | `destroy`、`set_image_description`、`unset_image_description` | — |
| `wp_color_management_surface_feedback_v1` | 3 | `destroy`、`get_preferred`、`get_preferred_parametric` | `preferred_changed`、`preferred_changed2` |
| `wp_image_description_creator_icc_v1` | 3 | `create`、`set_icc_file` | — |
| `wp_image_description_creator_params_v1` | 3 | `create`、`set_tf_named`、`set_tf_power`、`set_primaries_named`、`set_primaries`、`set_luminances`、`set_mastering_display_primaries`、`set_mastering_luminance`、`set_max_cll`、`set_max_fall` | — |
| `wp_image_description_v1` | 3 | `destroy`、`get_information` | `failed`、`ready`、`ready2` |
| `wp_image_description_info_v1` | 3 | — | `done`、`icc_file`、`primaries`、`primaries_named`、`tf_power`、`tf_named`、`luminances`、`target_primaries`、`target_luminance`、`target_max_cll`、`target_max_fall` |
| `wp_image_description_reference_v1` | 1 | `destroy` | — |

</details>

### color-representation-v1

- [ ] `wp_color_representation_manager_v1` バッファの色形式や色表現の管理機能を提供する。
- [ ] `wp_color_representation_surface_v1` サーフェスに用いるバッファの色表現を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_color_representation_manager_v1` | 1 | `destroy`、`get_surface` | `supported_alpha_mode`、`supported_coefficients_and_ranges`、`done` |
| `wp_color_representation_surface_v1` | 1 | `destroy`、`set_alpha_mode`、`set_coefficients_and_range`、`set_chroma_location` | — |

</details>

### commit-timing-v1

- [ ] `wp_commit_timing_manager_v1` サーフェス更新の提示時刻管理機能を提供する。
- [ ] `wp_commit_timer_v1` 次の更新を反映してよい最も早い時刻を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_commit_timing_manager_v1` | 1 | `destroy`、`get_timer` | — |
| `wp_commit_timer_v1` | 1 | `set_timestamp`、`destroy` | — |

</details>

### content-type-v1

種別の指定と保持に対応。種別による出力モードの切り替えは行わない。

- [x] `wp_content_type_manager_v1` サーフェスのコンテンツ種別設定を提供する。
- [x] `wp_content_type_v1` サーフェスのコンテンツ種別を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_content_type_manager_v1` | 1 | `destroy`、`get_surface_content_type` | — |
| `wp_content_type_v1` | 1 | `destroy`、`set_content_type` | — |

</details>

### cursor-shape-v1

ポインタ用。指定された形状を内蔵の AOSP カーソルに対応付け、[表示先に応じた色](wm.md)で描く。タブレットは未公開。

- [x] `wp_cursor_shape_manager_v1` ポインター機器のカーソル形状設定を提供する。
- [x] `wp_cursor_shape_device_v1` ポインター機器に表示するカーソル形状を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_cursor_shape_manager_v1` | 2 | `destroy`、`get_pointer`、`get_tablet_tool_v2` | — |
| `wp_cursor_shape_device_v1` | 2 | `destroy`、`set_shape` | — |

</details>

### drm-lease-v1

- [ ] `wp_drm_lease_device_v1` DRMリース可能なコネクターとリース作成機能を提供する。
- [ ] `wp_drm_lease_connector_v1` リース可能なDRMコネクターを表す。
- [ ] `wp_drm_lease_request_v1` DRMコネクターのリース要求を組み立てる。
- [ ] `wp_drm_lease_v1` 取得したDRMリースの状態を扱う。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_drm_lease_device_v1` | 1 | `create_lease_request`、`release` | `drm_fd`、`connector`、`done`、`released` |
| `wp_drm_lease_connector_v1` | 1 | `destroy` | `name`、`description`、`connector_id`、`done`、`withdrawn` |
| `wp_drm_lease_request_v1` | 1 | `request_connector`、`submit` | — |
| `wp_drm_lease_v1` | 1 | `destroy` | `lease_fd`、`finished` |

</details>

### ext-background-effect-v1

ヘッドレスと、描画先を GPU 内でコピーできる物理構成で公開。通常のウィンドウ、子 Surface、パネルの指定領域をぼかす。領域の合成途中で 256 矩形を超えると効果を省略する。KDE 独自の blur は別仕様。

- [x] `ext_background_effect_manager_v1` 背景効果の作成機能を提供する。
- [x] `ext_background_effect_surface_v1` サーフェスに背景ぼかしなどの効果を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_background_effect_manager_v1` | 1 | `destroy`、`get_background_effect` | `capabilities` |
| `ext_background_effect_surface_v1` | 1 | `destroy`、`set_blur_region` | — |

</details>

### ext-data-control-v1

認可した Shell と [clipboard_helpers](guide/settings.md) に公開。Seat ごとの通常選択と主選択を扱う。標準ビルドは [DMS の古い Offer が残る問題](wayland.md#dms-のクリップボード履歴) を避けるため、実行ファイル名が `dms` の接続に限り、このプロトコルの主選択を無効にする。

- [x] `ext_data_control_manager_v1` データデバイスを制御する機能を提供する。
- [x] `ext_data_control_device_v1` Seatのデータデバイスを管理する。
- [x] `ext_data_control_source_v1` 転送するデータの提供元を表す。
- [x] `ext_data_control_offer_v1` 受信可能な転送データを提示する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_data_control_manager_v1` | 1 | `create_data_source`、`get_data_device`、`destroy` | — |
| `ext_data_control_device_v1` | 1 | `set_selection`、`destroy`、`set_primary_selection` | `data_offer`、`selection`、`finished`、`primary_selection` |
| `ext_data_control_source_v1` | 1 | `offer`、`destroy` | `send`、`cancelled` |
| `ext_data_control_offer_v1` | 1 | `receive`、`destroy` | `offer` |

</details>

### ext-foreign-toplevel-list-v1

通常のアプリも一覧を取得できる。ウィンドウの操作には [Shell 用の別プロトコル](#wlr-foreign-toplevel-management-unstable-v1) を使う。

- [x] `ext_foreign_toplevel_list_v1` マッピング済みトップレベルウィンドウの一覧を提供する。
- [x] `ext_foreign_toplevel_handle_v1` 個別のトップレベルウィンドウを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_foreign_toplevel_list_v1` | 1 | `stop`、`destroy` | `toplevel`、`finished` |
| `ext_foreign_toplevel_handle_v1` | 1 | `destroy` | `closed`、`done`、`title`、`app_id`、`identifier` |

</details>

### ext-idle-notify-v1

- [x] `ext_idle_notifier_v1` アイドル状態通知の登録機能を提供する。
- [x] `ext_idle_notification_v1` 指定条件でアイドル状態の変化を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_idle_notifier_v1` | 2 | `destroy`、`get_idle_notification`、`get_input_idle_notification` | — |
| `ext_idle_notification_v1` | 2 | `destroy` | `idled`、`resumed` |

</details>

### ext-image-capture-source-v1

許可された Portal は Viewport または Toplevel を選択できる。個別の Viewport 用接続にはウィンドウ取得権限を与えない。

- [x] `ext_image_capture_source_v1` 画像キャプチャ対象を不透明な参照として表す。
- [x] `ext_output_image_capture_source_manager_v1` 出力画面を画像キャプチャ対象として取得する。
- [x] `ext_foreign_toplevel_image_capture_source_manager_v1` 外部トップレベルウィンドウを画像キャプチャ対象として取得する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_image_capture_source_v1` | 1 | `destroy` | — |
| `ext_output_image_capture_source_manager_v1` | 1 | `create_source`、`destroy` | — |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | `create_source`、`destroy` | — |

</details>

### ext-image-copy-capture-v1

[取得元](#ext-image-capture-source-v1) へのアクセスを認めた Portal と Viewport 専用接続に公開。通常の映像は XRGB8888 の SHM に加え、GPU が対応する場合は XRGB8888 の DMA-BUF にも転送できる。取得元と同じ寸法と、Axial が通知した modifier を指定する。`paint_cursors` でカーソルを映像に含められる。

- [x] `ext_image_copy_capture_manager_v1` 画像コピー方式のキャプチャを開始する機能を提供する。
- [x] `ext_image_copy_capture_session_v1` 画像キャプチャセッションを管理する。
- [x] `ext_image_copy_capture_frame_v1` キャプチャした1フレームの取得と状態を扱う。
- [x] `ext_image_copy_capture_cursor_session_v1` 選択した `wl_pointer` の [カーソルを単独で取得](wayland.md#カーソル単独の取得) する。位置をイベントで、透過画像を ARGB8888 の SHM で受け取る。移動だけでは画像を再送しない。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_image_copy_capture_manager_v1` | 1 | `create_session`、`create_pointer_cursor_session`、`destroy` | — |
| `ext_image_copy_capture_session_v1` | 1 | `create_frame`、`destroy` | `buffer_size`、`shm_format`、`dmabuf_device`、`dmabuf_format`、`done`、`stopped` |
| `ext_image_copy_capture_frame_v1` | 1 | `destroy`、`attach_buffer`、`damage_buffer`、`capture` | `transform`、`damage`、`presentation_time`、`ready`、`failed` |
| `ext_image_copy_capture_cursor_session_v1` | 1 | `destroy`、`get_capture_session` | `enter`、`leave`、`position`、`hotspot` |

</details>

### ext-session-lock-v1

通常のアプリ接続に公開する。画面取得用と特定の Seat に結びつけた専用接続には公開しない。[画面ロック時の入力と出力](wayland.md#画面ロック) を参照。

- [x] `ext_session_lock_manager_v1` セッションロック機能を提供する。
- [x] `ext_session_lock_v1` ロック状態を管理し、ロック画面サーフェスを作成する。
- [x] `ext_session_lock_surface_v1` セッションロック中に表示する画面を表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_session_lock_manager_v1` | 1 | `destroy`、`lock` | — |
| `ext_session_lock_v1` | 1 | `destroy`、`get_lock_surface`、`unlock_and_destroy` | `locked`、`finished` |
| `ext_session_lock_surface_v1` | 1 | `destroy`、`ack_configure` | `configure` |

</details>

### ext-transient-seat-v1

- [ ] `ext_transient_seat_manager_v1` 一時的なSeatの作成機能を提供する。
- [ ] `ext_transient_seat_v1` 一時的なSeatを表し、その入力機器を扱う。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_transient_seat_manager_v1` | 1 | `create`、`destroy` | — |
| `ext_transient_seat_v1` | 1 | `destroy` | `ready`、`denied` |

</details>

### ext-workspace-v1

共有 World は常に一つのアクティブな Workspace。すべてのデスクトップ出力を同じグループに所属させる。読み取り専用で、作成・削除・切り替えは提供しない。

- [x] `ext_workspace_manager_v1` 共有 World の情報と出力グループを列挙する。
- [x] `ext_workspace_group_handle_v1` 複数出力に割り当てられたワークスペース群を表す。
- [x] `ext_workspace_handle_v1` 共有 World の識別子、名前、アクティブ状態を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `ext_workspace_manager_v1` | 1 | `commit`、`stop` | `workspace_group`、`workspace`、`done`、`finished` |
| `ext_workspace_group_handle_v1` | 1 | `create_workspace`、`destroy` | `capabilities`、`output_enter`、`output_leave`、`workspace_enter`、`workspace_leave`、`removed` |
| `ext_workspace_handle_v1` | 1 | `destroy`、`activate`、`deactivate`、`assign`、`remove` | `id`、`name`、`coordinates`、`state`、`capabilities`、`removed` |

</details>

### fifo-v1

- [ ] `wp_fifo_manager_v1` サーフェス更新のFIFO制約機能を提供する。
- [ ] `wp_fifo_v1` サーフェスのバッファ提示をFIFO順に制約する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_fifo_manager_v1` | 1 | `destroy`、`get_fifo` | — |
| `wp_fifo_v1` | 1 | `set_barrier`、`wait_barrier`、`destroy` | — |

</details>

### fractional-scale-v1

- [ ] `wp_fractional_scale_manager_v1` 小数倍率スケーリング機能を提供する。
- [ ] `wp_fractional_scale_v1` サーフェスに適用する小数スケール倍率を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_fractional_scale_manager_v1` | 1 | `destroy`、`get_fractional_scale` | — |
| `wp_fractional_scale_v1` | 1 | `destroy` | `preferred_scale` |

</details>

### linux-drm-syncobj-v1

公開条件と Buffer の寿命は [Explicit Sync](buffers.md#explicit-sync) を参照。

- [x] `wp_linux_drm_syncobj_manager_v1` 明示的同期用DRM syncobj機能を提供する。
- [x] `wp_linux_drm_syncobj_timeline_v1` 同期オブジェクトのタイムラインを表す。
- [x] `wp_linux_drm_syncobj_surface_v1` サーフェスのバッファ同期点を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_linux_drm_syncobj_manager_v1` | 1 | `destroy`、`get_surface`、`import_timeline` | — |
| `wp_linux_drm_syncobj_timeline_v1` | 1 | `destroy` | — |
| `wp_linux_drm_syncobj_surface_v1` | 1 | `destroy`、`set_acquire_point`、`set_release_point` | — |

</details>

### pointer-warp-v1

同じポインターと Surface に対する現在の enter シリアルが必要。入力領域・画面の外、ポインターロック中、制限領域外、対象 Seat のロック中は移動しない。

- [x] `wp_pointer_warp_v1` サーフェス上の指定座標へポインターを移動する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_pointer_warp_v1` | 1 | `destroy`、`warp_pointer` | — |

</details>

### security-context-v1

- [ ] `wp_security_context_manager_v1` クライアントのセキュリティコンテキスト作成機能を提供する。
- [ ] `wp_security_context_v1` クライアントの権限や接続情報を伴うセキュリティコンテキストを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_security_context_manager_v1` | 1 | `destroy`、`create_listener` | — |
| `wp_security_context_v1` | 1 | `destroy`、`set_sandbox_engine`、`set_app_id`、`set_instance_id`、`commit` | — |

</details>

### single-pixel-buffer-v1

1×1 の事前乗算済み RGBA を BGRA8 に変換する。拡大には `wp_viewport` を使う。

- [x] `wp_single_pixel_buffer_manager_v1` 単色の1ピクセルバッファを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_single_pixel_buffer_manager_v1` | 1 | `destroy`、`create_u32_rgba_buffer` | — |

</details>

### tearing-control-v1

- [ ] `wp_tearing_control_manager_v1` サーフェスのティアリング制御機能を提供する。
- [ ] `wp_tearing_control_v1` サーフェスのティアリング許可方針を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wp_tearing_control_manager_v1` | 1 | `destroy`、`get_tearing_control` | — |
| `wp_tearing_control_v1` | 1 | `set_presentation_hint`、`destroy` | — |

</details>

### xdg-activation-v1

フォーカス中の入力に対応するシリアルを要求する。トークンは 5 秒以内に一度だけ使用できる。要求元の Seat ですでにキーボードフォーカスを持つ Window への再要求は、トークンを消費するだけで Viewport を動かさない。タスクバーからの明示的な Activate と WMC の `move` では対象全体が映るよう必要な分だけ Viewport を移動する。

- [x] `xdg_activation_v1` サーフェスのアクティブ化要求を管理する。
- [x] `xdg_activation_token_v1` サーフェスのアクティブ化に使うトークンを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_activation_v1` | 1 | `destroy`、`get_activation_token`、`activate` | — |
| `xdg_activation_token_v1` | 1 | `set_serial`、`set_app_id`、`set_surface`、`commit`、`destroy` | `done` |

</details>

### xdg-dialog-v1

親を前面化するとモーダルな子を優先してフォーカスする。親への操作制限はアプリ側で行う。

- [x] `xdg_wm_dialog_v1` トップレベルウィンドウに関連するダイアログ作成機能を提供する。
- [x] `xdg_dialog_v1` 親ウィンドウに関連付けるダイアログの役割を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_wm_dialog_v1` | 1 | `destroy`、`get_xdg_dialog` | — |
| `xdg_dialog_v1` | 1 | `destroy`、`set_modal`、`unset_modal` | — |

</details>

### xdg-session-management-v1

- [ ] `xdg_session_manager_v1` アプリケーションセッションの管理機能を提供する。
- [ ] `xdg_session_v1` アプリケーションのセッション情報を表す。
- [ ] `xdg_toplevel_session_v1` トップレベルウィンドウに結び付いたアプリケーションセッションを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_session_manager_v1` | 1 | `destroy`、`get_session` | — |
| `xdg_session_v1` | 1 | `destroy`、`remove`、`add_toplevel`、`restore_toplevel`、`remove_toplevel` | `created`、`restored`、`replaced` |
| `xdg_toplevel_session_v1` | 1 | `destroy`、`rename` | `restored` |

</details>

### xdg-system-bell-v1

起動時に `/usr/bin/canberra-gtk-play` があれば公開する。再生は同時に一つ、要求間隔は最短 250 ms。

- [x] `xdg_system_bell_v1` システムベル音の再生を要求する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_system_bell_v1` | 1 | `destroy`、`ring` | — |

</details>

### xdg-toplevel-drag-v1

- [x] `xdg_toplevel_drag_manager_v1` ドラッグ開始前に、未使用の `wl_data_source` にウィンドウの移動を関連付ける。
- [x] `xdg_toplevel_drag_v1` 既存のウィンドウやドラッグ中に切り離したタブをポインターに追従させる。

操作中の Seat では移動するウィンドウをドロップ先から除外する。[タブの切り離しと再結合](wayland.md#タブの切り離しと再結合)も参照。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_toplevel_drag_manager_v1` | 1 | `destroy`、`get_xdg_toplevel_drag` | — |
| `xdg_toplevel_drag_v1` | 1 | `destroy`、`attach` | — |

</details>

### xdg-toplevel-icon-v1

Axial はアイコンの指定と解除を Surface の commit 時に反映する。指定後にアイコンを破棄しても、名前と正方形の SHM バッファの参照は保持する。バッファを使うアイコンがまだ生きている間にバッファを破棄した場合のみ `no_buffer` を返す。Shell のタスクバーが表示に使うアイコンは Shell 側が選択する。

- [x] `xdg_toplevel_icon_manager_v1` トップレベルウィンドウ用アイコンの管理機能を提供する。
- [x] `xdg_toplevel_icon_v1` トップレベルウィンドウに設定するアイコンを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_toplevel_icon_manager_v1` | 1 | `destroy`、`create_icon`、`set_icon` | `icon_size`、`done` |
| `xdg_toplevel_icon_v1` | 1 | `destroy`、`set_name`、`add_buffer` | — |

</details>

### xdg-toplevel-tag-v1

タグと説明を保持する。タグによる配置規則は未実装。

- [x] `xdg_toplevel_tag_manager_v1` トップレベルウィンドウのタグ設定機能を提供する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_toplevel_tag_manager_v1` | 1 | `destroy`、`set_toplevel_tag`、`set_toplevel_description` | — |

</details>

### xwayland-shell-v1

`xwayland: true` のとき、Axial が起動した Xwayland にだけ v1 を公開する。通常のアプリのレジストリには現れない。[XWM](../../crates/axial-wl/src/wayland/xwm.rs) がウィンドウと Surface の対応を受け取る。

- [x] `xwayland_shell_v1` `get_xwayland_surface` で Xwayland 用の Surface を作る。
- [x] `xwayland_surface_v1` `set_serial` で渡したシリアルを使い、X11 ウィンドウと `wl_surface` を関連付ける。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xwayland_shell_v1` | 1 | `destroy`、`get_xwayland_surface` | — |
| `xwayland_surface_v1` | 1 | `set_serial`、`destroy` | — |

</details>

## Unstable

### fullscreen-shell-unstable-v1

- [ ] `zwp_fullscreen_shell_v1` 出力ごとに単一の全画面サーフェスを表示する。
- [ ] `zwp_fullscreen_shell_mode_feedback_v1` 全画面表示時の出力モード設定結果を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_fullscreen_shell_v1` | 1 | `release`、`present_surface`、`present_surface_for_mode` | `capability` |
| `zwp_fullscreen_shell_mode_feedback_v1` | 1 | — | `mode_successful`、`mode_failed`、`present_cancelled` |

</details>

### idle-inhibit-unstable-v1

表示中の Surface だけが抑止する。遮蔽判定には XRGB とクライアントが通知した不透明領域を使う。

- [x] `zwp_idle_inhibit_manager_v1` 画面のアイドル動作を抑止するオブジェクトを作成する。
- [x] `zwp_idle_inhibitor_v1` 関連サーフェス表示中の画面消灯やロックを抑止する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_idle_inhibit_manager_v1` | 1 | `destroy`、`create_inhibitor` | — |
| `zwp_idle_inhibitor_v1` | 1 | `destroy` | — |

</details>

### input-method-unstable-v1

- [ ] `zwp_input_method_context_v1` 入力メソッドとテキスト入力対象の状態や文字列を仲介する。
- [ ] `zwp_input_method_v1` キーボード入力から文字を合成する入力メソッドを提供する。
- [ ] `zwp_input_panel_v1` 入力メソッド用パネルのサーフェスを登録する。
- [ ] `zwp_input_panel_surface_v1` 入力パネルとして表示するサーフェスを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_input_method_context_v1` | 1 | `destroy`、`commit_string`、`preedit_string`、`preedit_styling`、`preedit_cursor`、`delete_surrounding_text`、`cursor_position`、`modifiers_map`、`keysym`、`grab_keyboard`、`key`、`modifiers`、`language`、`text_direction` | `surrounding_text`、`reset`、`content_type`、`invoke_action`、`commit_state`、`preferred_language` |
| `zwp_input_method_v1` | 1 | — | `activate`、`deactivate` |
| `zwp_input_panel_v1` | 1 | `get_input_panel_surface` | — |
| `zwp_input_panel_surface_v1` | 1 | `set_toplevel`、`set_overlay_panel` | — |

</details>

### input-timestamps-unstable-v1

- [ ] `zwp_input_timestamps_manager_v1` 入力イベントの高精度タイムスタンプ取得機能を作成する。
- [ ] `zwp_input_timestamps_v1` 指定された入力イベントの高精度タイムスタンプを通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_input_timestamps_manager_v1` | 1 | `destroy`、`get_keyboard_timestamps`、`get_pointer_timestamps`、`get_touch_timestamps` | — |
| `zwp_input_timestamps_v1` | 1 | `destroy` | `timestamp` |

</details>

### keyboard-shortcuts-inhibit-unstable-v1

Seat ごとにフォーカス中の Surface に適用し、アプリのグローバルショートカットも抑止する。[手元に残す操作](wayland.md#input) を除く。登録と発火通知には D-Bus の [GlobalShortcuts ポータル](guide/settings.md#アプリのグローバルショートカット) を使う。

- [x] `zwp_keyboard_shortcuts_inhibit_manager_v1` コンポジターのキーボードショートカット抑止機能を提供する。
- [x] `zwp_keyboard_shortcuts_inhibitor_v1` サーフェスがフォーカス中のショートカット抑止状態を制御する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | `destroy`、`inhibit_shortcuts` | — |
| `zwp_keyboard_shortcuts_inhibitor_v1` | 1 | `destroy` | `active`、`inactive` |

</details>

### linux-dmabuf-unstable-v1

Stable と同じ識別子を使用。独立した実装ではない。

- [x] `zwp_linux_dmabuf_v1` DMA-BUF を Wayland の画像バッファとして取り込む。
- [x] `zwp_linux_buffer_params_v1` プレーンの FD、オフセット、ストライド、modifier を指定する。
- [x] `zwp_linux_dmabuf_feedback_v1` 推奨 GPU と画素形式・modifier の組を通知する。フィードバック対応経路のみ。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_linux_dmabuf_v1` | 5 | `destroy`、`create_params`、`get_default_feedback`、`get_surface_feedback` | `format`、`modifier` |
| `zwp_linux_buffer_params_v1` | 5 | `destroy`、`add`、`create`、`create_immed` | `created`、`failed` |
| `zwp_linux_dmabuf_feedback_v1` | 5 | `destroy` | `done`、`format_table`、`main_device`、`tranche_done`、`tranche_target_device`、`tranche_formats`、`tranche_flags` |

</details>

### linux-explicit-synchronization-unstable-v1

- [ ] `zwp_linux_explicit_synchronization_v1` サーフェス単位の明示的なバッファ同期機能を作成する。
- [ ] `zwp_linux_surface_synchronization_v1` サーフェスのバッファ提出と解放を明示的に同期する。
- [ ] `zwp_linux_buffer_release_v1` コミット単位のバッファ解放とフェンスを通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_linux_explicit_synchronization_v1` | 2 | `destroy`、`get_synchronization` | — |
| `zwp_linux_surface_synchronization_v1` | 2 | `destroy`、`set_acquire_fence`、`get_release` | — |
| `zwp_linux_buffer_release_v1` | 1 | — | `fenced_release`、`immediate_release` |

</details>

### pointer-constraints-unstable-v1

ポインターが対象 Surface にあり、そのルートにキーボードフォーカスがあるときに矩形領域の制約を適用する。Seat の切り替えで未発動の一度限りの制約を消費しない。複雑な領域では有効化しない。解除時の位置ヒントは採用しない。

- [x] `zwp_pointer_constraints_v1` ポインターを固定または領域内に制限する機能を提供する。
- [x] `zwp_locked_pointer_v1` ポインターを固定し、固定状態の変化を通知する。
- [x] `zwp_confined_pointer_v1` ポインターの移動を指定領域内に制限する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_pointer_constraints_v1` | 1 | `destroy`、`lock_pointer`、`confine_pointer` | — |
| `zwp_locked_pointer_v1` | 1 | `destroy`、`set_cursor_position_hint`、`set_region` | `locked`、`unlocked` |
| `zwp_confined_pointer_v1` | 1 | `destroy`、`set_region` | `confined`、`unconfined` |

</details>

### pointer-gestures-unstable-v1

v3。物理タッチパッドの各ジェスチャーをフォーカス先へ転送する。1 ポインターで同時に扱うジェスチャーは一つ。フォーカス移動・デバイス取り外し時はキャンセルする。

- [x] `zwp_pointer_gestures_v1` タッチパッドのジェスチャー通知機能を提供する。
- [x] `zwp_pointer_gesture_swipe_v1` スワイプジェスチャーの開始、移動、終了を通知する。
- [x] `zwp_pointer_gesture_pinch_v1` ピンチジェスチャーの拡大縮小や回転を通知する。
- [x] `zwp_pointer_gesture_hold_v1` タッチパッドの長押しジェスチャーを通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_pointer_gestures_v1` | 3 | `get_swipe_gesture`、`get_pinch_gesture`、`release`、`get_hold_gesture` | — |
| `zwp_pointer_gesture_swipe_v1` | 3 | `destroy` | `begin`、`update`、`end` |
| `zwp_pointer_gesture_pinch_v1` | 3 | `destroy` | `begin`、`update`、`end` |
| `zwp_pointer_gesture_hold_v1` | 3 | `destroy` | `begin`、`end` |

</details>

### primary-selection-unstable-v1

Seat ごとにキーボードフォーカスへ主選択を通知する。通常のクリップボードとは独立。

- [x] `zwp_primary_selection_device_manager_v1` 主選択クリップボードの送受信機能を作成する。
- [x] `zwp_primary_selection_device_v1` Seatごとの主選択データの提供や受け取りを管理する。
- [x] `zwp_primary_selection_offer_v1` 主選択から受け取れるデータ形式と転送方法を表す。
- [x] `zwp_primary_selection_source_v1` 主選択として提供するデータ形式と転送処理を定義する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_primary_selection_device_manager_v1` | 1 | `create_source`、`get_device`、`destroy` | — |
| `zwp_primary_selection_device_v1` | 1 | `set_selection`、`destroy` | `data_offer`、`selection` |
| `zwp_primary_selection_offer_v1` | 1 | `receive`、`destroy` | `offer` |
| `zwp_primary_selection_source_v1` | 1 | `offer`、`destroy` | `send`、`cancelled` |

</details>

### relative-pointer-unstable-v1

実マウスは加速前後の移動量を送る。リモート入力は座標差を両方に使う。ロック中も相対移動を送り、WM 操作に使った移動量はアプリに送らない。

- [x] `zwp_relative_pointer_manager_v1` 相対ポインター入力オブジェクトを作成する。
- [x] `zwp_relative_pointer_v1` ポインターの相対移動量を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_relative_pointer_manager_v1` | 1 | `destroy`、`get_relative_pointer` | — |
| `zwp_relative_pointer_v1` | 1 | `destroy` | `relative_motion` |

</details>

### tablet-unstable-v1

- [ ] `zwp_tablet_manager_v1` グラフィックタブレット用Seatオブジェクトを作成する。
- [ ] `zwp_tablet_seat_v1` Seatに属するタブレットやペンを管理する。
- [ ] `zwp_tablet_tool_v1` タブレットのペンなど入力ツールを表す。
- [ ] `zwp_tablet_v1` グラフィックタブレット機器を表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_tablet_manager_v1` | 1 | `get_tablet_seat`、`destroy` | — |
| `zwp_tablet_seat_v1` | 1 | `destroy` | `tablet_added`、`tool_added` |
| `zwp_tablet_tool_v1` | 1 | `set_cursor`、`destroy` | `type`、`hardware_serial`、`hardware_id_wacom`、`capability`、`done`、`removed`、`proximity_in`、`proximity_out`、`down`、`up`、`motion`、`pressure`、`distance`、`tilt`、`rotation`、`slider`、`wheel`、`button`、`frame` |
| `zwp_tablet_v1` | 1 | `destroy` | `name`、`id`、`path`、`done`、`removed` |

</details>

### tablet-unstable-v2

Stable の tablet-v2 と共通の識別子。

- [ ] `zwp_tablet_manager_v2` Seat ごとのペンタブレット入力を取得する。
- [ ] `zwp_tablet_seat_v2` ペン、タブレット、パッドの追加を通知する。
- [ ] `zwp_tablet_tool_v2` ペンの位置、筆圧、傾き、接触を通知する。
- [ ] `zwp_tablet_v2` タブレット本体の名前や製品情報を通知する。
- [ ] `zwp_tablet_pad_ring_v2` パッドのリング操作を通知する。
- [ ] `zwp_tablet_pad_strip_v2` パッドの帯状センサーの操作を通知する。
- [ ] `zwp_tablet_pad_group_v2` 同じモードで動くボタンや操作部品をグループ化する。
- [ ] `zwp_tablet_pad_v2` パッド上のボタンや操作部品を管理する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_tablet_manager_v2` | 1 | `get_tablet_seat`、`destroy` | — |
| `zwp_tablet_seat_v2` | 1 | `destroy` | `tablet_added`、`tool_added`、`pad_added` |
| `zwp_tablet_tool_v2` | 1 | `set_cursor`、`destroy` | `type`、`hardware_serial`、`hardware_id_wacom`、`capability`、`done`、`removed`、`proximity_in`、`proximity_out`、`down`、`up`、`motion`、`pressure`、`distance`、`tilt`、`rotation`、`slider`、`wheel`、`button`、`frame` |
| `zwp_tablet_v2` | 1 | `destroy` | `name`、`id`、`path`、`done`、`removed` |
| `zwp_tablet_pad_ring_v2` | 1 | `set_feedback`、`destroy` | `source`、`angle`、`stop`、`frame` |
| `zwp_tablet_pad_strip_v2` | 1 | `set_feedback`、`destroy` | `source`、`position`、`stop`、`frame` |
| `zwp_tablet_pad_group_v2` | 1 | `destroy` | `buttons`、`ring`、`strip`、`modes`、`done`、`mode_switch` |
| `zwp_tablet_pad_v2` | 1 | `set_feedback`、`destroy` | `group`、`path`、`buttons`、`done`、`button`、`enter`、`leave`、`removed` |

</details>

### text-input-unstable-v1

- [ ] `zwp_text_input_v1` アプリのテキスト入力状態を入力メソッドへ伝える。
- [ ] `zwp_text_input_manager_v1` テキスト入力オブジェクトを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_text_input_v1` | 1 | `activate`、`deactivate`、`show_input_panel`、`hide_input_panel`、`reset`、`set_surrounding_text`、`set_content_type`、`set_cursor_rectangle`、`set_preferred_language`、`commit_state`、`invoke_action` | `enter`、`leave`、`modifiers_map`、`input_panel_state`、`preedit_string`、`preedit_styling`、`preedit_cursor`、`commit_string`、`cursor_position`、`delete_surrounding_text`、`keysym`、`language`、`text_direction` |
| `zwp_text_input_manager_v1` | 1 | `create_text_input` | — |

</details>

### text-input-unstable-v3

IME 接続の有無にかかわらずアプリへ公開。文字の確定には入力元 Seat で有効な入力欄が必要。

- [x] `zwp_text_input_v3` アプリのテキスト入力状態を入力メソッドへ伝える。
- [x] `zwp_text_input_manager_v3` テキスト入力オブジェクトを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_text_input_v3` | 2 | `destroy`、`enable`、`disable`、`set_surrounding_text`、`set_text_change_cause`、`set_content_type`、`set_cursor_rectangle`、`commit`、`set_available_actions`、`show_input_panel`、`hide_input_panel` | `enter`、`leave`、`preedit_string`、`commit_string`、`delete_surrounding_text`、`done`、`action`、`language`、`preedit_hint` |
| `zwp_text_input_manager_v3` | 2 | `destroy`、`get_text_input` | — |

</details>

### xdg-decoration-unstable-v1

- [x] `zxdg_decoration_manager_v1` ウィンドウ装飾の方式を管理するオブジェクトを作成する。
- [x] `zxdg_toplevel_decoration_v1` `decorations` に従い ServerSide（装飾なし）または ClientSide を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zxdg_decoration_manager_v1` | 2 | `destroy`、`get_toplevel_decoration` | — |
| `zxdg_toplevel_decoration_v1` | 2 | `destroy`、`set_mode`、`unset_mode` | `configure` |

</details>

### xdg-foreign-unstable-v1

- [ ] `zxdg_exporter_v1` サーフェスを他クライアントへ公開するハンドルを作成する。
- [ ] `zxdg_importer_v1` 公開されたサーフェスを取り込むハンドルを作成する。
- [ ] `zxdg_exported_v1` 公開対象サーフェスを参照するハンドルを表す。
- [ ] `zxdg_imported_v1` 取り込んだサーフェスとの親子関係を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zxdg_exporter_v1` | 1 | `destroy`、`export` | — |
| `zxdg_importer_v1` | 1 | `destroy`、`import` | — |
| `zxdg_exported_v1` | 1 | `destroy` | `handle` |
| `zxdg_imported_v1` | 1 | `destroy`、`set_parent_of` | `destroyed` |

</details>

### xdg-foreign-unstable-v2

公開した親に複数の子を関連付けられる。公開解除で関連付けを解除する。

- [x] `zxdg_exporter_v2` サーフェスを他クライアントへ公開するハンドルを作成する。
- [x] `zxdg_importer_v2` 公開されたサーフェスを取り込むハンドルを作成する。
- [x] `zxdg_exported_v2` 公開対象サーフェスを参照するハンドルを表す。
- [x] `zxdg_imported_v2` 取り込んだサーフェスとの親子関係を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zxdg_exporter_v2` | 1 | `destroy`、`export_toplevel` | — |
| `zxdg_importer_v2` | 1 | `destroy`、`import_toplevel` | — |
| `zxdg_exported_v2` | 1 | `destroy` | `handle` |
| `zxdg_imported_v2` | 1 | `destroy`、`set_parent_of` | `destroyed` |

</details>

### xdg-output-unstable-v1

デスクトップ出力向けに v3 を公開。

- [x] `zxdg_output_manager_v1` 出力の論理配置情報を扱うオブジェクトを作成する。
- [x] `zxdg_output_v1` コンポジター空間における出力の論理位置や寸法を表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zxdg_output_manager_v1` | 3 | `destroy`、`get_xdg_output` | — |
| `zxdg_output_v1` | 3 | `destroy` | `logical_position`、`logical_size`、`done`、`name`、`description` |

</details>

### xdg-shell-unstable-v5

旧 v5 は未対応。同名の Stable 版とは別の契約。

- [ ] `xdg_shell` デスクトップ向けウィンドウやポップアップを作成する。
- [ ] `xdg_surface` サーフェスにデスクトップ向けウィンドウ機能を与える。
- [ ] `xdg_popup` メニューなどに使う一時的なポップアップを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xdg_shell` | 1 | `destroy`、`use_unstable_version`、`get_xdg_surface`、`get_xdg_popup`、`pong` | `ping` |
| `xdg_surface` | 1 | `destroy`、`set_parent`、`set_title`、`set_app_id`、`show_window_menu`、`move`、`resize`、`ack_configure`、`set_window_geometry`、`set_maximized`、`unset_maximized`、`set_fullscreen`、`unset_fullscreen`、`set_minimized` | `configure`、`close` |
| `xdg_popup` | 1 | `destroy` | `popup_done` |

</details>

### xdg-shell-unstable-v6

- [ ] `zxdg_shell_v6` デスクトップ向けウィンドウやポップアップを作成する。
- [ ] `zxdg_positioner_v6` 親サーフェスに対する子サーフェスの配置規則を設定する。
- [ ] `zxdg_surface_v6` デスクトップUIサーフェスの基礎機能を提供する。
- [ ] `zxdg_toplevel_v6` 最大化や全画面化などを行うトップレベルウィンドウを表す。
- [ ] `zxdg_popup_v6` メニューやツールチップ用の一時的なポップアップを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zxdg_shell_v6` | 1 | `destroy`、`create_positioner`、`get_xdg_surface`、`pong` | `ping` |
| `zxdg_positioner_v6` | 1 | `destroy`、`set_size`、`set_anchor_rect`、`set_anchor`、`set_gravity`、`set_constraint_adjustment`、`set_offset` | — |
| `zxdg_surface_v6` | 1 | `destroy`、`get_toplevel`、`get_popup`、`set_window_geometry`、`ack_configure` | `configure` |
| `zxdg_toplevel_v6` | 1 | `destroy`、`set_parent`、`set_title`、`set_app_id`、`show_window_menu`、`move`、`resize`、`set_max_size`、`set_min_size`、`set_maximized`、`unset_maximized`、`set_fullscreen`、`unset_fullscreen`、`set_minimized` | `configure`、`close` |
| `zxdg_popup_v6` | 1 | `destroy`、`grab` | `configure`、`popup_done` |

</details>

### xwayland-keyboard-grab-unstable-v1

- [ ] `zwp_xwayland_keyboard_grab_manager_v1` Xwayland向けキーボード取得機能を作成する。
- [ ] `zwp_xwayland_keyboard_grab_v1` Xwaylandクライアントによるキーボード取得を表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_xwayland_keyboard_grab_manager_v1` | 1 | `destroy`、`grab_keyboard` | — |
| `zwp_xwayland_keyboard_grab_v1` | 1 | `destroy` | — |

</details>

## wlroots

### wlr-data-control-unstable-v1

認可した Shell と [clipboard_helpers](guide/settings.md) に公開。Seat ごとの通常選択と主選択を扱う。

- [x] `zwlr_data_control_manager_v1` データ転送用デバイスの生成を管理する。
- [x] `zwlr_data_control_device_v1` Seatのクリップボードや選択データを扱う。
- [x] `zwlr_data_control_source_v1` 他クライアントへ転送するデータを提供する。
- [x] `zwlr_data_control_offer_v1` 受信可能な転送データを提示する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_data_control_manager_v1` | 2 | `create_data_source`、`get_data_device`、`destroy` | — |
| `zwlr_data_control_device_v1` | 2 | `set_selection`、`destroy`、`set_primary_selection` | `data_offer`、`selection`、`finished`、`primary_selection` |
| `zwlr_data_control_source_v1` | 1 | `offer`、`destroy` | `send`、`cancelled` |
| `zwlr_data_control_offer_v1` | 1 | `receive`、`destroy` | `offer` |

</details>

### wlr-export-dmabuf-unstable-v1

- [ ] `zwlr_export_dmabuf_manager_v1` 画面内容のDMA-BUF取得を開始する。
- [ ] `zwlr_export_dmabuf_frame_v1` キャプチャした画面フレームのDMA-BUF情報を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_export_dmabuf_manager_v1` | 1 | `capture_output`、`destroy` | — |
| `zwlr_export_dmabuf_frame_v1` | 1 | `destroy` | `frame`、`object`、`ready`、`cancel` |

</details>

### wlr-foreign-toplevel-management-unstable-v1

[認可した Shell 接続](wayland.md#セッションとシェル) にのみ v1 を公開。activate は[操作元の Seat](wayland.md#shell-からの-window-操作) に適用する。v2 の全画面要求と v3 の親子通知は未対応。

- [x] `zwlr_foreign_toplevel_manager_v1` 開いているトップレベルウィンドウを列挙・管理する。
- [x] `zwlr_foreign_toplevel_handle_v1` 個別のトップレベルウィンドウの状態や操作を扱う。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_foreign_toplevel_manager_v1` | 3 | `stop` | `toplevel`、`finished` |
| `zwlr_foreign_toplevel_handle_v1` | 3 | `set_maximized`、`unset_maximized`、`set_minimized`、`unset_minimized`、`activate`、`close`、`set_rectangle`、`destroy`、`set_fullscreen`、`unset_fullscreen` | `title`、`app_id`、`output_enter`、`output_leave`、`state`、`done`、`closed`、`parent` |

</details>

### wlr-gamma-control-unstable-v1

- [ ] `zwlr_gamma_control_manager_v1` 出力ごとのガンマ制御を管理する。
- [ ] `zwlr_gamma_control_v1` 出力のガンマ補正テーブルを設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_gamma_control_manager_v1` | 1 | `get_gamma_control`、`destroy` | — |
| `zwlr_gamma_control_v1` | 1 | `set_gamma`、`destroy` | `gamma_size`、`failed` |

</details>

### wlr-input-inhibitor-unstable-v1

- [ ] `zwlr_input_inhibit_manager_v1` 他クライアントへの入力を抑止する制御を管理する。
- [ ] `zwlr_input_inhibitor_v1` 他クライアントへの入力イベントを抑止する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_input_inhibit_manager_v1` | 1 | `get_inhibitor` | — |
| `zwlr_input_inhibitor_v1` | 1 | `destroy` | — |

</details>

### wlr-layer-shell-unstable-v1

Headless の通常接続では v5 を公開。Noctalia のパネルとランチャーで動作を確認。Dux Modular Shell 2.1.2 ではヘッドレスでバーの生成、レイヤー破棄後の接続維持とランチャーへの操作要求を確認。

- [x] `zwlr_layer_shell_v1` デスクトップのレイヤーとして表示するサーフェスを作成する。
- [x] `zwlr_layer_surface_v1` レイヤーサーフェスの配置やサイズなどを設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_layer_shell_v1` | 5 | `get_layer_surface`、`destroy` | — |
| `zwlr_layer_surface_v1` | 5 | `set_size`、`set_anchor`、`set_exclusive_zone`、`set_margin`、`set_keyboard_interactivity`、`get_popup`、`ack_configure`、`destroy`、`set_layer`、`set_exclusive_edge` | `configure`、`closed` |

</details>

### wlr-output-management-unstable-v1

[実画面の配置](outputs.md#実画面の配置)に v3 まで対応。位置変更と 90 度単位の回転を受け付け、仮想画面は公開しない。

- [x] `zwlr_output_manager_v1` 出力デバイス構成の取得と変更を管理する。
- [x] `zwlr_output_head_v1` 出力デバイスの識別情報と状態を表す。
- [x] `zwlr_output_mode_v1` 出力の解像度やリフレッシュレートを表す。
- [x] `zwlr_output_configuration_v1` 出力構成の変更案を表す。
- [x] `zwlr_output_configuration_head_v1` 個別出力に適用する構成を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_output_manager_v1` | 4 | `create_configuration`、`stop` | `head`、`done`、`finished` |
| `zwlr_output_head_v1` | 4 | `release` | `name`、`description`、`physical_size`、`mode`、`enabled`、`current_mode`、`position`、`transform`、`scale`、`finished`、`make`、`model`、`serial_number`、`adaptive_sync` |
| `zwlr_output_mode_v1` | 3 | `release` | `size`、`refresh`、`preferred`、`finished` |
| `zwlr_output_configuration_v1` | 4 | `enable_head`、`disable_head`、`apply`、`test`、`destroy` | `succeeded`、`failed`、`cancelled` |
| `zwlr_output_configuration_head_v1` | 4 | `set_mode`、`set_custom_mode`、`set_position`、`set_transform`、`set_scale`、`set_adaptive_sync` | — |

</details>

### wlr-output-power-management-unstable-v1

- [ ] `zwlr_output_power_manager_v1` 出力ごとの電源管理を提供する。
- [ ] `zwlr_output_power_v1` 出力の電源モードを切り替える。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_output_power_manager_v1` | 1 | `get_output_power`、`destroy` | — |
| `zwlr_output_power_v1` | 1 | `set_mode`、`destroy` | `mode`、`failed` |

</details>

### wlr-screencopy-unstable-v1

v1。単一 Viewport の取得専用接続と、`--screencopy` 有効時の `/usr/bin/grim`（物理出力のみ）に公開。Portal は ext-image-copy-capture を使う。対象の Viewport 全体または指定矩形との交差部分を XRGB8888 の SHM に転送する。カーソルは選択可能。物理画面のロック、切断時に古い取得要求を無効化する。

- [x] `zwlr_screencopy_manager_v1` 出力画面のフレーム取得を開始する。
- [x] `zwlr_screencopy_frame_v1` 取得した画面フレームの内容と状態を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_screencopy_manager_v1` | 3 | `capture_output`、`capture_output_region`、`destroy` | — |
| `zwlr_screencopy_frame_v1` | 3 | `copy`、`destroy`、`copy_with_damage` | `buffer`、`flags`、`ready`、`failed`、`damage`、`linux_dmabuf`、`buffer_done` |

</details>

### wlr-virtual-pointer-unstable-v1

- [ ] `zwlr_virtual_pointer_v1` 指定したSeatや出力にポインター入力を送信する。
- [ ] `zwlr_virtual_pointer_manager_v1` 仮想ポインターの作成を管理する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwlr_virtual_pointer_v1` | 2 | `motion`、`motion_absolute`、`button`、`axis`、`frame`、`axis_source`、`axis_stop`、`axis_discrete`、`destroy` | — |
| `zwlr_virtual_pointer_manager_v1` | 2 | `create_virtual_pointer`、`destroy`、`create_virtual_pointer_with_output` | — |

</details>

## Misc

### gtk-primary-selection

- [ ] `gtk_primary_selection_device_manager` 主選択クリップボードの送受信機能を作成する。
- [ ] `gtk_primary_selection_device` Seatごとの主選択データの提供や受け取りを管理する。
- [ ] `gtk_primary_selection_offer` 主選択から受け取れるデータ形式と転送方法を表す。
- [ ] `gtk_primary_selection_source` 主選択として提供するデータ形式と転送処理を定義する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `gtk_primary_selection_device_manager` | 1 | `create_source`、`get_device`、`destroy` | — |
| `gtk_primary_selection_device` | 1 | `set_selection`、`destroy` | `data_offer`、`selection` |
| `gtk_primary_selection_offer` | 1 | `receive`、`destroy` | `offer` |
| `gtk_primary_selection_source` | 1 | `offer`、`destroy` | `send`、`cancelled` |

</details>

### input-method-unstable-v2

[Seat ごとの専用接続](wayland.md#ime-seat)に限定。所有者の `wl_seat` だけを公開。

- [x] `zwp_input_method_v2` テキスト入力対象と連携して文字を合成する入力メソッドを提供する。
- [x] `zwp_input_popup_surface_v2` 入力メソッドの候補表示などに使うポップアップを表す。
- [x] `zwp_input_method_keyboard_grab_v2` 入力メソッドがSeatのキーボード入力を取得する。
- [x] `zwp_input_method_manager_v2` 指定Seatで動作する入力メソッドを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_input_method_v2` | 1 | `commit_string`、`set_preedit_string`、`delete_surrounding_text`、`commit`、`get_input_popup_surface`、`grab_keyboard`、`destroy` | `activate`、`deactivate`、`surrounding_text`、`text_change_cause`、`content_type`、`done`、`unavailable` |
| `zwp_input_popup_surface_v2` | 1 | `destroy` | `text_input_rectangle` |
| `zwp_input_method_keyboard_grab_v2` | 1 | `release` | `keymap`、`key`、`modifiers`、`repeat_info` |
| `zwp_input_method_manager_v2` | 1 | `get_input_method`、`destroy` | — |

</details>

### server-decoration

- [x] `org_kde_kwin_server_decoration_manager` サーバー側ウィンドウ装飾の対応を通知し設定機能を提供する。
- [x] `org_kde_kwin_server_decoration` クライアント側の装飾または装飾なしを選択する。サーバー側の枠は描画しない。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_manager` | 1 | `create` | `default_mode` |
| `org_kde_kwin_server_decoration` | 1 | `release`、`request_mode` | `mode` |

</details>

### virtual-keyboard-unstable-v1

[Seat ごとの専用接続](wayland.md#ime-seat)に限定。所有者の `wl_seat` だけを公開。

- [x] `zwp_virtual_keyboard_v1` 仮想キーボードから物理キーボード相当の入力を送る。
- [x] `zwp_virtual_keyboard_manager_v1` 仮想キーボード入力オブジェクトを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_virtual_keyboard_v1` | 1 | `keymap`、`key`、`modifiers`、`destroy` | — |
| `zwp_virtual_keyboard_manager_v1` | 1 | `create_virtual_keyboard` | — |

</details>

## Experimental

### xx-input-method-v2

- [ ] `xx_input_method_v1` テキスト入力対象と連携して文字を合成する入力メソッドを提供する。
- [ ] `xx_input_popup_surface_v2` 入力候補などをカーソル付近に表示するポップアップを表す。
- [ ] `xx_input_popup_positioner_v1` 入力メソッド用ポップアップの配置規則を設定する。
- [ ] `xx_input_method_manager_v2` 指定Seatで動作する入力メソッドを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xx_input_method_v1` | 2 | `commit_string`、`set_preedit_string`、`delete_surrounding_text`、`commit`、`get_input_popup_surface`、`destroy` | `activate`、`deactivate`、`surrounding_text`、`text_change_cause`、`content_type`、`done`、`unavailable` |
| `xx_input_popup_surface_v2` | 1 | `ack_configure`、`reposition`、`destroy` | `start_configure`、`repositioned` |
| `xx_input_popup_positioner_v1` | 1 | `destroy`、`set_size`、`set_anchor`、`set_gravity`、`set_constraint_adjustment`、`set_offset`、`set_reactive` | — |
| `xx_input_method_manager_v2` | 2 | `get_input_method`、`get_positioner`、`destroy` | — |

</details>

### xx-session-management-v1

- [ ] `xx_session_manager_v1` アプリケーションセッションの作成と管理を行う。
- [ ] `xx_session_v1` アプリのサーフェス状態を保存するセッションを表す。
- [ ] `xx_toplevel_session_v1` セッションに登録されたトップレベルサーフェスを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `xx_session_manager_v1` | 1 | `destroy`、`get_session` | — |
| `xx_session_v1` | 1 | `destroy`、`remove`、`add_toplevel`、`restore_toplevel` | `created`、`restored`、`replaced` |
| `xx_toplevel_session_v1` | 1 | `destroy`、`remove` | `restored` |

</details>

## KDE Plasma

### appmenu

- [ ] `org_kde_kwin_appmenu_manager` アプリメニューのDBus接続情報を管理する。
- [ ] `org_kde_kwin_appmenu` アプリメニューのDBus接続先を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_appmenu_manager` | 2 | `create`、`release` | — |
| `org_kde_kwin_appmenu` | 2 | `set_address`、`release` | — |

</details>

### blur

ext-background-effect と同じ GPU 条件で公開し、同じ合成処理を使う。KDE の null 領域は全面。blur の commit 後に Surface を commit して反映し、解除には unset を使う。

- [x] `org_kde_kwin_blur_manager` ぼかし効果の領域を管理する。
- [x] `org_kde_kwin_blur` サーフェスにぼかし効果の領域を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_blur_manager` | 1 | `create`、`unset` | — |
| `org_kde_kwin_blur` | 1 | `commit`、`set_region`、`release` | — |

</details>

### contrast

- [ ] `org_kde_kwin_contrast_manager` コントラスト効果の領域を管理する。
- [ ] `org_kde_kwin_contrast` サーフェスにコントラスト効果の領域を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_contrast_manager` | 2 | `create`、`unset` | — |
| `org_kde_kwin_contrast` | 2 | `commit`、`set_region`、`set_contrast`、`set_intensity`、`set_saturation`、`release`、`set_frost`、`unset_frost` | — |

</details>

### dpms

- [ ] `org_kde_kwin_dpms_manager` 出力ごとのDPMS制御を提供する。
- [ ] `org_kde_kwin_dpms` 出力の電源状態を切り替える。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_dpms_manager` | 1 | `get` | — |
| `org_kde_kwin_dpms` | 1 | `set`、`release` | `supported`、`mode`、`done` |

</details>

### fake-input

- [ ] `org_kde_kwin_fake_input` 仮想的なキーボードやポインター入力を送信する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_fake_input` | 5 | `authenticate`、`pointer_motion`、`button`、`axis`、`touch_down`、`touch_motion`、`touch_up`、`touch_cancel`、`touch_frame`、`pointer_motion_absolute`、`keyboard_key`、`destroy` | — |

</details>

### fullscreen-shell

- [ ] `_wl_fullscreen_shell` 各出力に全画面サーフェスを一つ表示する。
- [ ] `_wl_fullscreen_shell_mode_feedback` 全画面シェルの表示モード変更結果を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `_wl_fullscreen_shell` | 1 | `release`、`present_surface`、`present_surface_for_mode` | `capability` |
| `_wl_fullscreen_shell_mode_feedback` | 1 | — | `mode_successful`、`mode_failed`、`present_cancelled` |

</details>

### idle

ext-idle-notify の通常タイマーと同じ Seat と抑止規則を使う。simulate_user_activity の効果は呼び出したタイマーに限定する。

- [x] `org_kde_kwin_idle` アイドル時間監視を管理する。
- [x] `org_kde_kwin_idle_timeout` 指定時間のアイドル状態を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_idle` | 1 | `get_idle_timeout` | — |
| `org_kde_kwin_idle_timeout` | 1 | `release`、`simulate_user_activity` | `idle`、`resumed` |

</details>

### kde-external-brightness-v1

- [ ] `kde_external_brightness_v1` 外部ディスプレイ輝度デバイスを管理する。
- [ ] `kde_external_brightness_device_v1` 輝度デバイスの明るさを取得・変更する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_external_brightness_v1` | 2 | `destroy`、`create_brightness_control` | — |
| `kde_external_brightness_device_v1` | 2 | `destroy`、`set_internal`、`set_edid`、`set_max_brightness`、`commit`、`set_observed_brightness` | `requested_brightness` |

</details>

### kde-lockscreen-overlay-v1

- [ ] `kde_lockscreen_overlay_v1` ロック画面の上に表示するサーフェスを作成する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_lockscreen_overlay_v1` | 1 | `allow`、`destroy` | — |

</details>

### kde-output-device-v2

- [ ] `kde_output_device_v2` 出力デバイスの情報と対応モードを表す。
- [ ] `kde_output_device_mode_v2` 出力デバイスの表示モードを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_output_device_v2` | 11 | — | `geometry`、`current_mode`、`mode`、`done`、`scale`、`edid`、`enabled`、`uuid`、`serial_number`、`eisa_id`、`capabilities`、`overscan`、`vrr_policy`、`rgb_range`、`name`、`high_dynamic_range`、`sdr_brightness`、`wide_color_gamut`、`auto_rotate_policy`、`icc_profile_path`、`brightness_metadata`、`brightness_overrides`、`sdr_gamut_wideness`、`color_profile_source`、`brightness`、`color_power_tradeoff`、`dimming` |
| `kde_output_device_mode_v2` | 1 | — | `size`、`refresh`、`preferred`、`removed` |

</details>

### kde-output-management-v2

- [ ] `kde_output_management_v2` クライアントから出力構成を取得・変更する。
- [ ] `kde_output_configuration_v2` 個別出力の構成を指定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_output_management_v2` | 12 | `create_configuration` | — |
| `kde_output_configuration_v2` | 12 | `enable`、`mode`、`transform`、`position`、`scale`、`apply`、`destroy`、`overscan`、`set_vrr_policy`、`set_rgb_range`、`set_primary_output`、`set_priority`、`set_high_dynamic_range`、`set_sdr_brightness`、`set_wide_color_gamut`、`set_auto_rotate_policy`、`set_icc_profile_path`、`set_brightness_overrides`、`set_sdr_gamut_wideness`、`set_color_profile_source`、`set_brightness`、`set_color_power_tradeoff`、`set_dimming` | `applied`、`failed`、`failure_reason` |

</details>

### kde-output-order-v1

デスクトップに公開中の出力を、接続中の実画面の登録順、続いて仮想出力の ID 順で通知する。取得専用の接続には公開しない。

- [x] `kde_output_order_v1` 出力の表示順序を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_output_order_v1` | 1 | `destroy` | `output`、`done` |

</details>

### kde-primary-output-v1

出力順の先頭の wl_output 名を通知する。取り外しと再接続に追従する。

- [x] `kde_primary_output_v1` プライマリ出力を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_primary_output_v1` | 2 | `destroy` | `primary_output` |

</details>

### kde-screen-edge-v1

- [ ] `kde_screen_edge_manager_v1` 画面端の動作を管理する。
- [ ] `kde_auto_hide_screen_edge_v1` パネル自動隠蔽用の画面端を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `kde_screen_edge_manager_v1` | 1 | `destroy`、`get_auto_hide_screen_edge` | — |
| `kde_auto_hide_screen_edge_v1` | 1 | `destroy`、`deactivate`、`activate` | — |

</details>

### keystate

v4。[認可した Shell 接続](wayland.md#セッションとシェル) にだけ公開し、主 Seat の Caps Lock、Num Lock、Scroll Lock を通知する。

- [x] `org_kde_kwin_keystate` ロックキーの状態と変化を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_keystate` | 5 | `fetchStates`、`destroy` | `stateChanged` |

</details>

### org-kde-plasma-virtual-desktop

- [ ] `org_kde_plasma_virtual_desktop_management` 仮想デスクトップの一覧と切替を管理する。
- [ ] `org_kde_plasma_virtual_desktop` 個々の仮想デスクトップの情報を表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_plasma_virtual_desktop_management` | 2 | `get_virtual_desktop`、`request_create_virtual_desktop`、`request_remove_virtual_desktop` | `desktop_created`、`desktop_removed`、`done`、`rows` |
| `org_kde_plasma_virtual_desktop` | 1 | `request_activate` | `desktop_id`、`name`、`activated`、`deactivated`、`done`、`removed` |

</details>

### output-management

- [ ] `org_kde_kwin_outputmanagement` クライアントから出力構成を管理する。
- [ ] `org_kde_kwin_outputconfiguration` 個別出力の構成を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_outputmanagement` | 4 | `create_configuration` | — |
| `org_kde_kwin_outputconfiguration` | 4 | `enable`、`mode`、`transform`、`position`、`scale`、`apply`、`scalef`、`colorcurves`、`destroy`、`overscan`、`set_vrr_policy` | `applied`、`failed` |

</details>

### outputdevice

- [ ] `org_kde_kwin_outputdevice` 出力デバイスとその表示モードを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_outputdevice` | 4 | — | `geometry`、`mode`、`done`、`scale`、`edid`、`enabled`、`uuid`、`scalef`、`colorcurves`、`serial_number`、`eisa_id`、`capabilities`、`overscan`、`vrr_policy` |

</details>

### plasma-shell

- [ ] `org_kde_plasma_shell` パネルやデスクトップなどのシェル用サーフェスを作成する。
- [ ] `org_kde_plasma_surface` Plasmaサーフェスの役割やメタデータを設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_plasma_shell` | 8 | `get_surface` | — |
| `org_kde_plasma_surface` | 8 | `destroy`、`set_output`、`set_position`、`set_role`、`set_panel_behavior`、`set_skip_taskbar`、`panel_auto_hide_hide`、`panel_auto_hide_show`、`set_panel_takes_focus`、`set_skip_switcher`、`open_under_cursor` | `auto_hidden_panel_hidden`、`auto_hidden_panel_shown` |

</details>

### plasma-window-management

- [ ] `org_kde_plasma_window_management` アプリケーションウィンドウの一覧と管理を提供する。
- [ ] `org_kde_plasma_window` 個別ウィンドウの状態や操作を扱う。
- [ ] `org_kde_plasma_activation_feedback` ウィンドウ起動時の視覚的フィードバックを管理する。
- [ ] `org_kde_plasma_activation` 起動要求に対するアクティベーション情報を扱う。
- [ ] `org_kde_plasma_stacking_order` ウィンドウの重なり順を通知する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_plasma_window_management` | 18 | `show_desktop`、`get_window`、`get_window_by_uuid`、`get_stacking_order` | `show_desktop_changed`、`window`、`stacking_order_changed`、`stacking_order_uuid_changed`、`window_with_uuid`、`stacking_order_changed_2` |
| `org_kde_plasma_window` | 18 | `set_state`、`set_virtual_desktop`、`set_minimized_geometry`、`unset_minimized_geometry`、`close`、`request_move`、`request_resize`、`destroy`、`get_icon`、`request_enter_virtual_desktop`、`request_enter_new_virtual_desktop`、`request_leave_virtual_desktop`、`request_enter_activity`、`request_leave_activity`、`send_to_output` | `title_changed`、`app_id_changed`、`state_changed`、`virtual_desktop_changed`、`themed_icon_name_changed`、`unmapped`、`initial_state`、`parent_window`、`geometry`、`icon_changed`、`pid_changed`、`virtual_desktop_entered`、`virtual_desktop_left`、`application_menu`、`activity_entered`、`activity_left`、`resource_name_changed`、`client_geometry` |
| `org_kde_plasma_activation_feedback` | 1 | `destroy` | `activation` |
| `org_kde_plasma_activation` | 1 | `destroy` | `app_id`、`finished` |
| `org_kde_plasma_stacking_order` | 17 | — | `window`、`done` |

</details>

### remote-access

- [ ] `org_kde_kwin_remote_access_manager` リモートアクセス用の描画済みGBMバッファを受け渡す。
- [ ] `org_kde_kwin_remote_buffer` リモートバッファのライフサイクルを制御する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_remote_access_manager` | 1 | `get_buffer`、`release` | `buffer_ready` |
| `org_kde_kwin_remote_buffer` | 1 | `release` | `gbm_handle` |

</details>

### server-decoration-palette

- [ ] `org_kde_kwin_server_decoration_palette_manager` サーバー側装飾の配色管理を提供する。
- [ ] `org_kde_kwin_server_decoration_palette` ウィンドウ装飾に使う色パレットを設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_palette_manager` | 1 | `create` | — |
| `org_kde_kwin_server_decoration_palette` | 1 | `set_palette`、`release` | — |

</details>

### server-decoration (KDE)

- [x] `org_kde_kwin_server_decoration_manager` サーバー側ウィンドウ装飾の対応を通知し設定機能を提供する。
- [x] `org_kde_kwin_server_decoration` クライアント側の装飾または装飾なしを選択する。サーバー側の枠は描画しない。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_manager` | 1 | `create` | `default_mode` |
| `org_kde_kwin_server_decoration` | 1 | `release`、`request_mode` | `mode` |

</details>

### shadow

- [ ] `org_kde_kwin_shadow_manager` ウィンドウ影の設定を管理する。
- [ ] `org_kde_kwin_shadow` サーフェス周囲の影の形状と画像を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_shadow_manager` | 2 | `create`、`unset`、`destroy` | — |
| `org_kde_kwin_shadow` | 2 | `commit`、`attach_left`、`attach_top_left`、`attach_top`、`attach_top_right`、`attach_right`、`attach_bottom_right`、`attach_bottom`、`attach_bottom_left`、`set_left_offset`、`set_top_offset`、`set_right_offset`、`set_bottom_offset`、`destroy` | — |

</details>

### slide

- [ ] `org_kde_kwin_slide_manager` スライド遷移効果を管理する。
- [ ] `org_kde_kwin_slide` サーフェスのスライド方向と距離を設定する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `org_kde_kwin_slide_manager` | 1 | `create`、`unset` | — |
| `org_kde_kwin_slide` | 1 | `commit`、`set_location`、`set_offset`、`release` | — |

</details>

### surface-extension

- [ ] `qt_surface_extension` Qtサーフェス拡張機能を管理する。
- [ ] `qt_extended_surface` Qtサーフェスの追加メタデータや操作を提供する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `qt_surface_extension` | 1 | `get_extended_surface` | — |
| `qt_extended_surface` | 1 | `update_generic_property`、`set_content_orientation_mask`、`set_window_flags`、`raise`、`lower` | `onscreen_visibility`、`set_generic_property`、`close` |

</details>

### text-input-unstable-v2

- [ ] `zwp_text_input_v2` 入力メソッド向けにテキスト入力状態や編集操作を通知する。
- [ ] `zwp_text_input_manager_v2` テキスト入力オブジェクトを管理する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zwp_text_input_v2` | 1 | `destroy`、`enable`、`disable`、`show_input_panel`、`hide_input_panel`、`set_surrounding_text`、`set_content_type`、`set_cursor_rectangle`、`set_preferred_language`、`update_state` | `enter`、`leave`、`input_panel_state`、`preedit_string`、`preedit_styling`、`preedit_cursor`、`commit_string`、`cursor_position`、`delete_surrounding_text`、`modifiers_map`、`keysym`、`language`、`text_direction`、`configure_surrounding_text`、`input_method_changed` |
| `zwp_text_input_manager_v2` | 1 | `destroy`、`get_text_input` | — |

</details>

### text-input

- [ ] `wl_text_input` テキスト入力状態と編集操作を通知する。
- [ ] `wl_text_input_manager` テキスト入力オブジェクトを生成・管理する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_text_input` | 1 | `activate`、`deactivate`、`show_input_panel`、`hide_input_panel`、`reset`、`set_surrounding_text`、`set_content_type`、`set_cursor_rectangle`、`set_preferred_language`、`commit_state`、`invoke_action` | `enter`、`leave`、`modifiers_map`、`input_panel_state`、`preedit_string`、`preedit_styling`、`preedit_cursor`、`commit_string`、`cursor_position`、`delete_surrounding_text`、`keysym`、`language`、`text_direction` |
| `wl_text_input_manager` | 1 | `create_text_input` | — |

</details>

### wayland-eglstream-controller（KDE Plasma）

- [ ] `wl_eglstream_controller` EGLStreamのWayland接続を制御する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_eglstream_controller` | 2 | `attach_eglstream_consumer`、`attach_eglstream_consumer_attribs` | — |

</details>

### zkde-screencast-unstable-v1

- [ ] `zkde_screencast_unstable_v1` ディスプレイやウィンドウのPipeWire画面配信を管理する。
- [ ] `zkde_screencast_stream_unstable_v1` 個々の画面配信ストリームを表す。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `zkde_screencast_unstable_v1` | 4 | `stream_output`、`stream_window`、`destroy`、`stream_virtual_output`、`stream_region`、`stream_virtual_output_with_description` | — |
| `zkde_screencast_stream_unstable_v1` | 4 | `close` | `closed`、`created`、`failed` |

</details>

## DRM と EGLStream

### wayland-drm

- [ ] `wl_drm` Wayland上でDRM認証情報やバッファ形式を扱う。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_drm` | 2 | `authenticate`、`create_buffer`、`create_planar_buffer`、`create_prime_buffer` | `device`、`format`、`authenticated`、`capabilities` |

</details>

### wayland-eglstream-controller（DRM と EGLStream）

- [ ] `wl_eglstream_controller` EGLStreamのWayland接続を制御する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_eglstream_controller` | 2 | `attach_eglstream_consumer`、`attach_eglstream_consumer_attribs` | — |

</details>

### wayland-eglstream

- [ ] `wl_eglstream` EGLStreamをWaylandサーフェスへ関連付ける。
- [ ] `wl_eglstream_display` Waylandディスプレイ上のEGLStream機能を提供する。

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `wl_eglstream` | 1 | — | — |
| `wl_eglstream_display` | 1 | `create_stream`、`swap_interval` | `caps`、`swapinterval_override` |

</details>

## axial-settings-v1

[Axial 専用の XML](../../crates/axial-wl/axial-settings-v1.xml)。設定ファイルを指定して起動したセッションで、Axial が確認した `axial-ui` にだけ公開する。[プレビューと記録の処理](../../crates/axial-wl/src/wayland/preview.rs) は接続ごとに管理する。

| 版 | 追加した機能 |
|---|---|
| 1 | 設定の照会、[画面配置・回転とスケジューラーの 15 秒間の試用](architecture.md#設定画面からの試用)、確定と復元 |
| 2 | 接続中の仮想 Seat の通知、操作した Seat の[キー記録](architecture.md#アプリのショートカットとキー記録) |
| 3 | 記録時に `started` で 10 秒の制限時間、`recording_key` で押下を通知。入力欄の更新には記録終了時の `recorded` を使う |

<details>
<summary>要求とイベント</summary>

| API | XML 版 | 要求 | イベント |
|---|---:|---|---|
| `axial_settings_v1` | 3 | `preview_layout`、`inspect`、`preview_schedule`、`keep`、`revert`、`destroy`、`record_shortcut` | `current`、`connector`、`started`、`kept`、`reverted`、`failed`、`virtual_seat`、`recorded`、`recording_key` |

</details>
