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

別の TTY にログインし、一般ユーザーでリポジトリのルートから実行します。例ではサイズ変更を試せる Zenity のテキスト表示を起動し、120秒で終了します。

```bash
GDK_BACKEND=wayland GSK_RENDERER=cairo target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- \
  zenity --text-info --filename=README.md --width=800 --height=600
```

**Ctrl + Alt + Esc** で終了します。`--` 以降に指定したクライアントの終了時にも停止します。クライアントを省くと背景とカーソルだけを確認できます。`--duration` を省くと時間制限はありません。

## 操作

**Mod は既定で左右どちらの Super キーでも使えます。** 左クリックでウィンドウにフォーカスします。Mod を押したままマウスを動かすと、カーソルの画面座標を固定して操作します。ボタンを押す必要はありません。

| 押したままにするキー | 入力 | 動作 |
| --- | --- | --- |
| Mod | ホイール | カーソル位置を中心にズーム |
| Mod | 矢印 / マウス移動 | Viewport を移動 |
| Mod + Ctrl | 矢印 / マウス移動 | フォーカス中のウィンドウだけを Viewport と同量移動し、画面上の位置を維持 |
| Mod + Alt | 矢印 / マウス移動 | フォーカス中のウィンドウをリサイズ |
| Mod + Ctrl + Alt | マウス移動 | Ctrl の移動と Alt のリサイズを同時に実行 |

- 移動はすべて固定グリッド単位です。矢印は1回1マス、マウスは動いた量を軸ごとに累積し、操作中から最寄りのマスにスナップします。タイトルバーのドラッグにも適用します。ズーム倍率を変えても論理上のマスの大きさは変わりません。
- 矢印でのリサイズは左上を固定し、右・下で次のグリッド線まで拡大、左・上で縮小します。
- マウスでのリサイズは、横と縦で最初に動いた方向をそれぞれ拡大方向にします。例えば左へ動かしてから下へ動かすと、右上を固定して広がります。逆に動かすと縮みます。
- マウス操作中は Ctrl と Alt を切り替えられます。リサイズは滑らかに反映し、Mod を離したときに変更した軸のサイズと位置をグリッドに揃えます。アプリの最小・最大サイズを優先します。
- Mod + 0 で Viewport をリセット、Mod + H で最小化、Mod + Tab で復元、Mod + Q で閉じます。

Mod キーとグリッドの既定値は `super` と `128x128` 論理ピクセルです。`--` の前に `--mod home --grid 64x48` を加えるか、環境変数 `AXIAL_MOD` と `AXIAL_GRID` を設定します。コマンドラインの指定を優先します。キー名は `super`、`leftsuper`、`rightsuper`、`home`、`capslock`、または Linux evdev キーコードの数値（例 `102` は Home）が使えます。

### 2ウィンドウでの確認

次の例では、片方をクリックして Mod + Ctrl でマウスを動かし、選んだ方だけが画面上にとどまることを確認できます。続けて Alt も押し、リサイズが加わることを試してください。

```bash
GDK_BACKEND=wayland GSK_RENDERER=cairo target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- sh -c '
    zenity --text-info --filename=README.md --width=800 --height=600 &
    zenity --text-info --filename=axial-architecture.md --width=640 --height=480
    wait'
```

Zenity を左上から中央、右端、右下へ移動し、背景に別の画面の断片が出ないか、ウィンドウやポインタが途中で切れないかを確認します。サイズ変更、クリック位置、静止後と終了時の応答も確認してください。2台接続時は `--output` を変更して1台ずつ試します。`--hz 30` と `--hz 60` の違いを調べるときは同じ出力で比較してください。周波数だけでは DSC の有無は判定できません。

## 4K で画面が帯状に崩れる場合

RTX 4070 SUPER では、Vulkan が確保した画像を直接 KMS に渡すと、GPU で全画素が一致していても実画面では左上以外が崩れる例がありました。[Gamescope の類似報告](https://github.com/ValveSoftware/gamescope/issues/2309)を参考に、GBM に `SCANOUT | RENDERING` を指定して確保したメモリに Vulkan で直接描画します。起動ログの `GBM scanout` 2行で使用した配置とバイト数を確認できます。実表示の判定には TTY での確認が必要です。
