# Axial

[仕様書](axial-architecture.md) に沿った、単一 GPU・単一出力の Wayland コンポジタです。クライアントは SHM の ARGB8888 / XRGB8888 に対応します。

## ビルドと画面を切り替えない検証

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libgbm（`gbm_bo_create_with_modifiers2` 対応）、libseat、libinput、libevdev、libudev、xkbcommon、pkg-config が必要です。以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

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

`offscreen` は4K画像の色・透明度・描画順に加え、補間中の矩形の四辺とグリッドの位置を照合します。`shm_tree` は専用ソケットで実際のクライアントを動かし、同期サブサーフェス、再アタッチ、アニメーション中の描画と入力座標、フレーム通知を検証します。ページフリップの完了だけをテスト側から通知します。

`--probe` は GBM で表示用バッファを2枚確保し、DMA-BUF として Vulkan に取り込んで描画します。DRM にも同じ2枚を登録し、カーネルから読み戻した形式、寸法、modifier、pitch、offset を照合します。モード変更や画面への表示は行いません。`card2` と `DP-5` は直前の `grep` で確認した名前に置き換えてください。

## 設定

日本語コメント付きの [config.yaml](config.yaml) を用意しています。標準の保存先は `~/.config/axial/config.yaml` です。`XDG_CONFIG_HOME` を指定している場合はその下の `axial/config.yaml` を読みます。初回は次のようにコピーできます。

```bash
dir="${XDG_CONFIG_HOME:-$HOME/.config}/axial"
mkdir -p "$dir"
cp -n config.yaml "$dir/config.yaml"
target/debug/axial --check-config
```

変更は次回起動時に反映されます。ファイルがなくても既定値で動作します。`--print-config` で既定の設定例を表示し、`--check-config --config ./config.yaml` で任意のファイルを画面切り替えなしで検証できます。グリッドと Mod はコマンドライン、環境変数、YAML の順で優先します。

変更する項目だけを書けます。例えば、端末を開くキーを **Mod + Enter**、リサイズを **Mod + Shift**、方向キーを **J / L / I / K** にする設定です。

```yaml
terminal: [konsole, --separate]
shortcuts:
  terminal: Mod+Enter
  resize: Mod+Shift
  carry_resize: Mod+Ctrl+Shift
  left: J
  right: L
  up: I
  down: K
```

`terminal` は実行ファイルと引数の配列です。シェルは介しません。`shortcuts` では物理キー名を使い、英字の大文字・小文字は区別しません。大文字の入力には `Shift` を明示します。同じ操作条件に対する二重割り当てはエラーになります。たとえば方向キーに `H` を使うなら、最小化の `Mod+H` も変更してください。

### アニメーション

移動・ズーム・リサイズ・ウィンドウの表示と最小化に共通の曲線を使います。設定を変えたら Axial を再起動してください。

```yaml
animation:
  duration_ms: 150
  easing: [0.25, 1.0, 0.5, 1.0]
  mod_zoom: 0.90
  grid_opacity: 0.06
```

`easing` は `cubic-bezier(x1, y1, x2, y2)` の順で指定します。X は時間で 0〜1、Y は進み具合で、負の値や 1 を超える値も使えます。極端な曲線で大きさが反転しないよう、拡大縮小時には制御点を制限します。

| 動き | `easing` |
| --- | --- |
| 素早く動き出してゆっくり止まる（既定） | `[0.25, 1.0, 0.5, 1.0]` |
| 等速 | `[0, 0, 1, 1]` |
| ゆっくり加速して減速 | `[0.42, 0, 0.58, 1]` |
| 少し行き過ぎて戻る | `[0.34, 1.56, 0.64, 1]` |

`duration_ms` は 0〜2000 ミリ秒で、0 なら即時に切り替わります。`mod_zoom` は Mod を押したときの倍率（0.05〜1）、`grid_opacity` は背景グリッドの不透明度（0〜1、0 なら非表示）です。

### キーボードと日本語入力

- 日本語配列は `keyboard.layout: jp` と `model: jp106`、英語配列の例は `us` と `pc105` です。既定のリピートは長押し600ミリ秒後から毎秒25回です。`repeat_rate: 0` で無効にできます。
- 既定の `ime: fcitx5` では、`gdbus` でセッションバス上の Fcitx5 に専用の Wayland 接続を渡します。Fcitx5 が未起動なら D-Bus が起動します。TTY にセッションバスがない場合は起動コマンドの先頭に `dbus-run-session --` を付けてください。
- Axial から起動した GTK と Qt のアプリには `GTK_IM_MODULE=fcitx` と `QT_IM_MODULE=fcitx` を渡します。Fcitx5、Mozc および各アプリ用の入力モジュールを用意し、Fcitx5 の入力メソッドに Mozc を追加してください。`ime: ibus` は両方に `ibus` を設定し、`ime: inherit` は起動元の環境を引き継ぎます。
- 端末で `a` を短く押して1文字だけ入ることを確認します。続いて Fcitx5 の切り替えキー（例として半角／全角や Ctrl + Space）を押し、`nihon` → Space → Enter で「日本」を確定します。

## TTY での表示確認

別の TTY にログインし、一般ユーザーでリポジトリのルートから起動します。ここではリポジトリの設定例を直接読み込み、120秒で自動終了します。

```bash
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

**Home + Enter** で端末を開けます。既定の端末は Konsole です。**Mod + Q** で端末を閉じても Axial は動作を続けます。**Ctrl + Alt + Esc** で Axial を終了します。`--config` を省くとユーザーの設定、`--duration` を省くと時間制限なしで起動します。

サイズ変更を試す場合は、次のように Zenity のテキスト表示を起動できます。`--` の後に指定したクライアントを閉じると Axial も終了します。

```bash
GDK_BACKEND=wayland GSK_RENDERER=cairo target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- \
  zenity --text-info --filename=README.md --width=800 --height=600
```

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
- マウスでのリサイズも操作中からグリッド単位です。横と縦の移動量を別々に累積し、半マスを越えると動かす辺が次のグリッド線へ移ります。枠のドラッグにも適用します。アプリの最小・最大サイズを優先します。
- Mod + Alt では、各軸で最初に動いた方向に広がります。例えば左へ動かしてから下へ動かすと、右上を固定して広がります。逆に動かすと縮みます。最初のサイズがマスに合わない場合も反対の辺は固定し、キーを離したときの再調整は行いません。
- Mod + 0 で Viewport をリセット、Mod + H で最小化、Mod + Tab で復元、Mod + Q で閉じます。

Mod を押すとカーソルを中心に一時的に縮小し、ウィンドウの背面に薄いグリッドを表示します。ホイールで倍率を調整した後も、Mod を離すと移動先のカーソル直下の地点を保って 100% に戻ります。

Mod を押している間は、離したときに戻る Viewport の範囲を青い枠で表示します。枠はウィンドウの上にも見え、入力を妨げません。端末から VS Code や Edge を起動すると専用プロファイルで別インスタンスを開きます。これらのアプリの拡張機能、設定、ログイン状態は別管理です。

### アニメーションの手動確認

1. ウィンドウの角にカーソルを置き、Mod を押して縮小と背景のグリッドを確認します。
2. ホイールを回し、カーソル下の角が動かずに倍率だけが変わることを確認します。
3. Mod + 矢印で移動してから Mod を離し、移動先で 100% に戻ることを確認します。
4. Mod + Alt を押したままマウスをゆっくり左右に動かし、片側の辺だけがグリッド線ごとに移動することを確認します。離した瞬間にもう一度ずれないことも確認します。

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
