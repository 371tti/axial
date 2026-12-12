# Axial

[仕様書](axial-architecture.md) に沿った、単一 GPU・単一出力の Wayland コンポジタです。クライアントは SHM の ARGB8888 / XRGB8888 に対応します。

## ビルドと画面を切り替えない検証

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libseat、libinput、libudev、xkbcommon、pkg-config が必要です。以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

```bash
cargo build --workspace --locked
cargo test --workspace --locked
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LAYER_VALIDATE_SYNC=1
cargo run --locked -p axial-renderer --example offscreen
cargo test --locked -p axial-core shm_tree -- --ignored --nocapture
grep -H '^connected$' /sys/class/drm/card*-*/status
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
```

`offscreen` は4K画像の色・透明度・描画順を照合します。`shm_tree` は専用ソケットで実際のクライアントを動かし、同期サブサーフェス、再アタッチ、描画、入力座標、フレーム通知を検証します。ページフリップの完了だけをテスト側から通知します。

`--probe` は Vulkan 描画、DMA-BUF の出力、DRM フレームバッファ2枚の登録までを確認します。モード変更や画面への表示は行いません。`card2` と `DP-5` は直前の `grep` で確認した名前に置き換えてください。

## TTY での表示確認

別の TTY にログインし、一般ユーザーでリポジトリのルートから実行します。例では GTK 4 の Zenity をソフトウェア描画で起動し、30秒で終了します。

```bash
GDK_BACKEND=wayland GSK_RENDERER=cairo target/debug/axial \
  --output DP-5 --hz 60 --duration 30 -- zenity --info --text='Axial SHM test'
```

**Ctrl + Alt + Esc** で終了します。`--` 以降に指定したクライアントの終了時にも停止します。クライアントを省くと背景とカーソルだけを確認できます。`--duration` を省くと時間制限はありません。

- Super + 左ドラッグで移動、右ドラッグでサイズ変更、中ドラッグでカメラ移動
- Super + ホイールで拡大縮小、Super + 0 でカメラをリセット
- Super + H で最小化、Super + Tab で復元、Super + Q でウィンドウを閉じる

移動・サイズ変更中の縞や左右の重複、ポインタとクリック位置のずれ、静止後と終了時の応答を確認してください。2台接続時は `--output` を変更して1台ずつ試します。`--hz 30` と `--hz 60` の違いを調べるときは同じ出力で比較してください。周波数だけでは DSC の有無は判定できません。
