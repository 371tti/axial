# Wayland API 実装状況

現行の `crates/axial-wl` 実装と設計書の差分をまとめる。実装状況はコード上で Global 作成または委譲が確認できるものに限る。

## 実装済み

| Global / Protocol | 状況 |
|---|---|
| `wl_compositor` / `wl_subcompositor` | Surface と Subsurface を扱う。 |
| `wl_shm` | Shared memory Buffer を扱う。 |
| `wl_output` / `wl_seat` | 出力とキーボード・ポインターを公開。 |
| `xdg_wm_base` | XDG toplevel / popup を処理。 |
| `zwlr_layer_shell_v1` | Layer Surface を管理。 |
| `wp_viewporter` | State と委譲を初期化。 |
| `wl_data_device_manager` | Selection / DnD を扱う。 |
| `ext_foreign_toplevel_list_v1` | Toplevel の追加・削除・title/app_id 更新を通知。 |
| `zwp_linux_dmabuf_v1` | `enable_dmabuf` 呼び出し時に作成。常時公開ではない。 |
| `ext_output_image_capture_source_manager_v1` / `ext_image_copy_capture_manager_v1` | 画面共有を有効にした場合に公開。Viewport 破棄時は取得を停止。 |
| `zwp_text_input_manager_v3` | IME Socket 初期化時に作成。 |
| `zwp_input_method_manager_v2` / `zwp_virtual_keyboard_manager_v1` | IME 用の信頼済み peer に限定して作成。 |
| `zxdg_output_manager_v1` | [DesktopOnly で v3 を登録](crates/axial-wl/src/wayland/screencopy.rs)。 |
| `zwlr_foreign_toplevel_manager_v1` | 設定から起動した Shell 専用。v1 の一覧・状態通知と操作要求。表示先ごとに出入りを通知。 |

## 未対応と優先度

- 設定から起動した Noctalia が管理 API v1 を bind することをヘッドレスで確認済み。v2 の全画面要求と v3 の親子関係通知は未対応。
- P2 で `xdg_activation_v1` の起動元トークンとフォーカス許可を検討する。
- Fractional Scale、Explicit Sync、Presentation Feedback は現行仕様の対象外。

[初期化](crates/axial-wl/src/wayland.rs) と [設計書](axial-architecture.md) に基づく。実アプリでの動作確認は別途必要。
