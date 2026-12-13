# Axial

[仕様書](axial-architecture.md) に沿った、単一 GPU・単一出力の Wayland コンポジタです。クライアントは SHM の ARGB8888 / XRGB8888 に対応します。

## ビルドと画面を切り替えない検証

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libgbm（`gbm_bo_create_with_modifiers2` 対応）、libseat、libinput、libudev、xkbcommon、pkg-config が必要です。以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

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

`--probe` は GBM で表示用バッファを2枚確保し、DMA-BUF として Vulkan に取り込んで描画します。DRM にも同じ2枚を登録し、カーネルから読み戻した形式、寸法、modifier、pitch、offset を照合します。モード変更や画面への表示は行いません。`card2` と `DP-5` は直前の `grep` で確認した名前に置き換えてください。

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

Zenity を左上から中央、右端、右下へ移動し、背景に別の画面の断片が出ないか、ウィンドウやポインタが途中で切れないかを確認します。サイズ変更、クリック位置、静止後と終了時の応答も確認してください。2台接続時は `--output` を変更して1台ずつ試します。`--hz 30` と `--hz 60` の違いを調べるときは同じ出力で比較してください。周波数だけでは DSC の有無は判定できません。

## 4K で画面が帯状に崩れる場合

RTX 4070 SUPER では、Vulkan が確保した画像を直接 KMS に渡すと、GPU で全画素が一致していても実画面では左上以外が崩れる例がありました。[Gamescope の類似報告](https://github.com/ValveSoftware/gamescope/issues/2309)を参考に、GBM に `SCANOUT | RENDERING` を指定して確保したメモリに Vulkan で直接描画します。起動ログの `GBM scanout` 2行で使用した配置とバイト数を確認できます。実表示の判定には TTY での確認が必要です。
