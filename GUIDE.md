# Axial 利用ガイド

[Axial の概要](README.md) · [設定例](config.yaml) · [設計仕様](axial-architecture.md) · [Wayland API](wayland-api.md)

| やりたいこと | 参照先 |
|---|---|
| 初めて起動する | [ビルドと起動](#ビルドと起動) · [ログイン画面に登録](#ログイン画面から起動) |
| ウィンドウを動かす | [基本操作](#操作) · [検索と配置](#wmc) · [複数のモニター](#複数の物理出力) |
| 環境を整える | [設定とショートカット](#設定) · [日本語入力](#キーボードと日本語入力) · [シェル](#シェルとアプリの起動) |
| 画面を共有する | [Discord](#discord-で画面を共有する) · [リモートデスクトップ](#リモートデスクトップ) · [Windows から接続](#windows-x64-クライアント) |
| Viewport を追加・操作する | [操作 GUI](#viewport-操作-gui) · [Computer Use](#computer-use) |
| 描画を検証する | [画面を切り替えない検証](#画面を切り替えない検証) · [実機確認](#tty-での表示確認) · [4K の表示崩れ](#4k-で画面が帯状に崩れる場合) |

## ビルドと起動

以下のコマンドはリポジトリのルートで実行します。別の端末から接続するだけなら、[クライアントの手順](#リモートデスクトップ)に進んでください。

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libgbm（`gbm_bo_create_with_modifiers2` 対応）、libseat、libinput、libevdev、libudev、libdbus-1、xkbcommon、Cairo、pkg-config が必要です。

```bash
cargo build --locked -p axial
target/debug/axial --check-config --config ./config.yaml
```

**実画面で試す場合**は別の TTY にログインし、一般ユーザーで `./run.sh` を実行します。Alacritty が開いたら、Super を押しながらマウスを動かして表示範囲を移動してみてください。**Ctrl + Alt + Esc** で終了します。

**現在のデスクトップを維持する場合**は、次のコマンドで画面に表示せずに30秒間起動できます。

```bash
target/debug/axial --headless 1280x720 --duration 30
```

### run.sh で起動

`./run.sh` はビルド後、利用可能な最初の DRM カード上の接続画面を自動選択して Alacritty を開きます。画面ごとに画素数が最大のモードの中から最高 Hz を選び、検出順に左から右に並べます。端末を閉じるか **Ctrl + Alt + Esc** で終了します。出力名、Hz、実行秒数の順に指定できます。秒数を省くと時間制限はありません。

```bash
./run.sh DP-5 60 30
./run.sh DP-5 60 120 --capture --agent alice
./run.sh --headless 1280x720 --duration 30 --agent seat0 -- alacritty
```

先頭がオプションなら引数をそのまま Axial に渡します。たとえば `./run.sh --output DP-5 --hz 60` なら、設定したシェルを自動起動し、端末は必要なときだけ **Home + Enter** で開けます。`AXIAL_VALIDATION=1` で Vulkan と同期の検証を有効にできます。起動先のアプリにもこの環境変数の設定が継承されます。

## ログイン画面から起動

ログイン画面のセッション一覧に Axial を追加するには、リポジトリから次を実行します。

```bash
./install.sh
```

リリース版をビルドし、`/usr/share/wayland-sessions/axial.desktop` と `/usr/local/bin/axial-session` を登録します。起動時に画面とモードを自動選択します。既存の登録にも反映するには再度 `./install.sh` を実行してください。出力名やリフレッシュレートを変える場合は `/usr/local/bin/axial-session` の `args` を編集してください。登録を外すときは `./install.sh uninstall` を実行します。

## 操作

**Mod は既定で左右どちらの Super キーでも使えます。** 左クリックでウィンドウにフォーカスします。Mod を押したままマウスを動かすと、カーソルの画面座標を固定して操作します。ボタンを押す必要はありません。

| キー | 動作 |
| --- | --- |
| Mod + ホイール | カーソル位置を中心にズーム |
| Mod + 矢印 | Viewport をグリッド単位でパン |
| Mod + Ctrl + 矢印 | フォーカス中のウィンドウを運ぶ。位置を Viewport と同量動かし、画面上の位置を維持 |
| Mod + Alt + 矢印 | フォーカス中のウィンドウをグリッド単位でリサイズ |
| Mod + Ctrl + Alt + 矢印 | その方向のウィンドウへフォーカスを移し、カメラを最小量だけ追従。候補が画面外なら直交方向にも必要な分だけ動かす |
| Mod + Shift + 矢印 | Viewport を次のウィンドウ境界までパン |
| Mod + Ctrl + Shift + 矢印 | フォーカス中のウィンドウを次の境界まで運ぶ |
| Mod + Alt + Shift + 矢印 | フォーカス中のウィンドウを次の境界までリサイズ |
| Mod + Ctrl + Alt + Shift + 矢印 | その方向のウィンドウへフォーカスし、カメラを中央寄せ |

- マウス移動は固定グリッド単位です。動いた量を軸ごとに累積し、操作中から最寄りのマスにスナップします。タイトルバーのドラッグにも適用します。ズーム倍率を変えても論理上のマスの大きさは変わりません。
- Shift 付きのパンと同伴移動は進行方向側の辺同士を合わせます。Shift 付きリサイズでは動かす辺から候補の両辺を探します。候補は最小化されていない通常ウィンドウと物理 Viewport（現在の Viewport を含む）です。操作対象自身は候補から除きます。直交方向に重なる候補のうち、進行方向で最も近い境界にスナップし、候補がなければ動きません。
- Shift 付きで運ぶ操作は、移動先で正の面積が重なる最前面の通常ウィンドウと位置だけを交換します。カメラは実際に生じた移動分だけ追従し、連鎖的な交換はしません。
- Alt の矢印リサイズでは、左右・上下の各軸で片方の辺を固定します。各軸で最初に成功した拡張が、Mod を離すまでその軸の動かす辺を決めます。Alt や Shift を切り替えても辺の選択を保ち、逆向きのキーで縮小できます。左を押したまま右を押すと右辺を固定して縮み、上を押したまま下を押すと下辺を固定して縮みます。サイズ制約で拡張に失敗したキーは辺を選びません。Esc による取り消しはありません。
- 矢印の方向フォーカスは、現在のウィンドウ中心からその方向の半平面にある候補を選びます。直交方向に重なる候補を優先し、その中で進行方向の辺までの距離、直交方向の中心距離、重なり順（前面優先）、ID の順で決めます。通常はカメラを最小量だけ動かして候補を画面内に入れ、Shift 付きでは中央に配置します。
- マウス操作は従来どおりです。Mod + マウス移動で Viewport を移動し、Ctrl で運ぶ、Alt でリサイズ、Ctrl + Alt で移動とリサイズを同時に行います。マウスリサイズは操作中からグリッド単位で、横と縦の移動量を別々に累積します。枠のドラッグにも適用し、アプリの最小・最大サイズを優先します。
- Mod + 0 で Viewport をリセット、Mod + H で最小化、Mod + Tab で復元、Mod + Q で閉じます。

Mod を押すとカーソルを中心に一時的に縮小し、ウィンドウの背面に薄いグリッドを表示します。ホイールで倍率を調整した後も、Mod を離すと移動先のカーソル直下の地点を保って 100% に戻ります。

Mod を押している間は、離したときに戻る Viewport の範囲を青い枠で表示します。他の Viewport はオレンジの枠と左上の名前で表示します。枠はウィンドウの上にも見え、入力を妨げません。

### WMC

| キー | 操作 |
|---|---|
| **Mod + M** | `move`。対象までカメラを移動します。ウィンドウの位置とサイズはそのままです。 |
| **Mod + C** | `call`。現在の Viewport にウィンドウを呼び出します。カメラは動きません。 |

長押しでキーをリピートします。Shift + ←/→・Home/End で範囲選択、Ctrl + A で全選択、Ctrl + ←/→・Backspace/Delete で単語単位の移動・削除ができます。Ctrl + C/X/V には `wl-clipboard` が必要です。`foo_bar#12` のような名前も入力でき、補完時には名前を引用符で囲みます。

キーを離して検索文字列を入力します。**↑ ↓** で候補を選び、**Tab** で `名前#ID` に確定します。**Enter** でプレビューを適用、**Esc** で取り消します。コマンド名は入力不要です。候補が1件でも検索文字列だけでは実行しません。

例えばブラウザと端末を左右に並べるには、**Mod + C** → `fire` → **Tab** → `|` → `alac` → **Tab** → **Enter** と入力します。名前が同じ場合はタイトルと ID で区別できます。検索には `name:`、`proc:`、`app:`、`type:dialog`、`pid:`、`tag:`、`#12` も使えます。空白区切りで条件を絞り込み、空白を含む値は `name:"Visual Studio Code"` のように囲みます。

| Call の入力例（ID は例） | 配置 |
|---|---|
| `Firefox#12` | Viewport のグリッド領域に広げる |
| `Code#37 \| (Firefox#12 / Alacritty#24)` | 左にエディタ、右上にブラウザ、右下に端末 |
| `Code#37:4 \| _:2 \| Firefox#12` | 左を4マス幅、間を2マス空け、残りを右に配分 |
| `Firefox#12 + Alacritty#24` | 同じ矩形に重ね、端末を前面にする |

異なる演算子は括弧で分けます。緑の枠は Viewport です。最小サイズにより右や上にはみ出す部分もプレビューに表示します。対象や制約が変わって適用が拒否されたら、更新された配置を確認して再度 **Enter** を押します。

キーは YAML の `shortcuts.wmc_move` と `shortcuts.wmc_call` で変更できます。

## 複数の物理出力

出力指定を省略すると自動選択します。`--output` だけなら対象の1台を最高解像度・最高 Hz で起動します。`--hz` は希望の Hz を推奨解像度で探します。主画面と追加画面を指定する例です。端子名は実機に合わせます。

```bash
target/debug/axial --output DP-5 --hz 60 --secondary DP-2 30 3840 0 --duration 120
```

`--secondary 端子名 Hz X Y` は繰り返し指定できます。X、Y は追加画面のワールド座標の左上です。主画面と同じ領域を見る場合は `0 0` を指定します。各画面は独立した表示周期とバッファを使います。

主画面から指定順に右へ並びます。すべての物理画面で seat0 を共有し、ポインタを左右の端から移すと移動先のカメラを Mod で操作できます。操作中と Grab 中は移動しません。パネルとそのポップアップは Shell が指定した出力に表示します。出力を省略した場合は主画面に表示します。画面共有は出力ごとに選べます。端子を外すと Viewport を保持したまま wl_output を解除し、パネルとその出力の画面共有を閉じます。再接続したら、共有先を選び直してください。

`--output`、`--secondary`、`--hz` をすべて省略した場合は、起動後に同一カードの空き端子につないだ画面を右端に追加します。明示指定時は指定した端子だけを使用します。再接続時は起動時と同じ条件で表示モードを選び直します。明示した Hz に対応しない端子は停止したままになります。仮想画面のサイズは起動時のままです。切断時の Page Flip 完了が確認できない場合、その出力はバッファを保持したまま通知を待ちます。

縦置き画面は YAML の `rotations: {DP-2: 270}` で指定できます。端子名は実機に合わせ、描画を時計回りに回す角度を 0、90、180、270 から選びます。未指定は 0 度です。90 度と 270 度では 3840×2160 の画面を 2160×3840 として配置・共有します。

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

音量キーと音量キーを送るローラーは、WirePlumber の `wpctl` で既定の出力を 5% 刻みで調整します（上限 100%）。ミュートは出力とマイクに対応します。再生操作は Axial と同じ D-Bus セッションの MPRIS プレーヤーに届きます。再生中、次に一時停止中のプレーヤーを優先します。専用バスで起動した場合は、再生アプリも Axial 内で起動してください。

`shortcuts.commands` には追加・変更する割り当てだけを書きます。Linux の `KEY_*` 名（接頭辞は省略可）、マウスの `BTN_*` 名、修飾キーとの組み合わせを使えます。配列はコマンドと引数、文字列は組み込み操作です。`null` でそのメディアキーの既定動作を解除できます。

```yaml
shortcuts:
  commands:
    F13: play_pause
    BTN_SIDE: previous
    Mod+BTN_EXTRA: next
    Mod+E: [dolphin]
    BrightnessUp: [brightnessctl, set, "+5%"]
    MicMute: null
```

組み込み操作は `volume_up`、`volume_down`、`mute`、`mic_mute`、`play_pause`、`play`、`pause`、`stop`、`previous`、`next` です。独自 HID レポートや `REL_DIAL` のみを送るデバイスは対象外です。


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

## シェルとアプリの起動

RD の仮想出力は `Axial-view-<名前>` として公開されます。新しい出力を自動検出するシェル、またはその出力を指定したパネルを使ってください。映像のキーフレーム通知に対応するため、RD サーバーとクライアントは同じ版に更新してください。

YAML の `shell: []` を `shell: [noctalia]` に変更すると起動時に実行します。既定の `[]` では起動しません。端末と同様に引数を配列で指定し、シェルが終了しても Axial は動作を続けます。パネル用に wlr-layer-shell と wp_viewporter、出力情報用に xdg-output、タイトルとアプリ ID の一覧用に ext-foreign-toplevel-list を提供します。

Noctalia のランチャーを使う場合は、次の設定を既存の YAML に統合します。再起動後に Mod + Space でランチャーを開き、アプリ名を入力して Enter で起動できます。端末から開くコマンドは `noctalia msg panel-open launcher` です。

```yaml
shell: [noctalia]
shortcuts:
  commands:
    Mod+Space: [noctalia, msg, panel-open, launcher]
```

名前付きカーソルは Axial 起動時の環境変数 `XCURSOR_THEME`（既定は `default`）と `XCURSOR_SIZE`（既定は 24）で設定できます。アニメーションは先頭フレームのみ表示します。

クリップボード管理用の ext-data-control と wlr-data-control は、設定から起動したシェル自身にだけ公開します。

ウィンドウ一覧からの選択・最小化・最大化・終了には wlr-foreign-toplevel-management v1 を使います。操作できるのは設定から起動したシェル自身です。起動スクリプトを挟む場合は `exec` でシェルに置き換えてください。

起動するアプリには Axial の Wayland 接続を渡し、ユーザーのプロファイル設定を引き継ぎます。従来の専用ディレクトリを自動変更・削除しません。別のデスクトップですでに同じプロファイルのアプリが起動中の場合、そのプロセスに新規ウィンドウの要求が届くことがあります。別インスタンスが必要な場合だけ、たとえば `code --user-data-dir="$XDG_RUNTIME_DIR/axial-code" .` で一時プロファイルを指定できます。

GPU 共有に必要な機能がある環境では linux-dmabuf を公開します。対応形式は単一プレーンの ARGB8888 と XRGB8888 です。アプリが選ぶ描画方式はアプリやドライバにも依存します。動作比較には `es2gears_wayland -info` と `GSK_RENDERER=cairo zenity --info` を使えます。

### 画面外のプレビュー

`thumbnail_fps: 5` で Mod 中に他の Viewport にも映らない Window を画面下に縮小表示します。前面から横一列に収まる分を表示します。最後にコミットされた Surface を合成し、プレビュー用のフレーム通知は毎秒最大5回に抑えます。自力で描画するアプリの更新は制限しません。`0` は追加の更新要求なし、既定の `null` は非表示です。

## Discord で画面を共有する

Arch Linux では次のパッケージを入れ、PipeWire と WirePlumber が動作しているユーザーで起動します。

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
AXIAL_PORTAL=1 ./run.sh DP-5 60
```

他のセッションの Discord を終了し、Axial 内の端末から `discord --ozone-platform=wayland` を起動します。Discord の画面共有で「全画面」を選んだら、共有する **Viewport を一つ** 選びます。`Axial-1` は主 Viewport（seat0）です。追加の物理画面は指定順に `Axial-2`、`Axial-3` と表示されます。例えば `./run.sh DP-5 60 --agent alice --agent bob` では `Axial-view-alice` と `Axial-view-bob` も選べます。仮想 Viewport は一般アプリやシェルのモニター一覧には出ません。

配信中は Portal のフレーム要求に合わせて、選択したカメラで合成した結果を更新します。実画面に提出した画像は各出力のページフリップ、カーソル除外など取得専用の画像は GPU 完了に合わせて、読み戻しバッファから Portal の `wl_shm` に転送します。ウィンドウ単位の共有には未対応です。

`run.sh` は専用 D-Bus で [Portal 設定](session/xdg-desktop-portal/axial-portals.conf) と [Viewport 選択設定](session/xdg-desktop-portal-wlr.ini) を読みます。`AXIAL_PORTAL=1` は wlr 未導入時にエラー終了し、`AXIAL_PORTAL=0` は専用バスを無効にします。独自ソケット用の `--capture` は Discord には不要です。

**PrintScreen**（SysRq / Print）で `grim` が主 Viewport の PNG を保存します。保存先は `GRIM_DEFAULT_DIR`、XDG の画像フォルダ、作業ディレクトリの順です。撮影用に Axial が起動した grim にだけ専用の Wayland 接続を渡します。`run.sh` は grim または wlr があれば `--screencopy` を付けます。バイナリを直接起動するときは明示してください。

動画が止まる場合は `AXIAL_CAPTURE_TRACE=1 ./run.sh DP-5 60 2>capture.log` で起動します。`screencopy request` と `screencopy ready` の繰り返し、Viewport 番号、時刻の進みを確認できます。ログに画像は記録しません。

共有先が出ない場合は Axial の端末で以下を実行します。`u 1` はモニター共有に対応していることを示します。

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

## リモートデスクトップ

開発中の機能です。接続ごとに一時 Viewport と入力用の Seat を割り当てます。

### サーバーの起動

Axial を起動し、同じユーザーの端末からサーバーを起動します。既存の YAML に `preallocated_seats: 0` がある場合は 1 以上に変更して Axial を再起動してください。同時接続数に合わせて予備 Seat を用意します。

```bash
# サーバー側。引数省略ならローカル限定
cargo run --release -p axial-rd-server -- 0.0.0.0
# LAN 内の別端末側。IP はサーバーが表示したものに置き換える
cargo run --release -p axial-rd-client -- 192.168.0.26
```

接続コードの入力を求められたら、サーバーが起動時に表示したコードを入力します。非対話実行ではクライアントの `AXIAL_RD_TOKEN` に設定します。サーバーにも同じ環境変数を設定すると固定コードを使えます（空白を含まない印字可能 ASCII 12〜128文字）。ローカル限定の既定値 `127.0.0.1:7410` ではコード不要です。

**信頼できる LAN 専用です。** コード・映像・入力は平文です。`0.0.0.0` は全 IPv4 インターフェースで待ち受けます。LAN のみに絞るには LAN 側の IP を指定します。サーバーのファイアウォールでは信頼する端末からの TCP と UDP の両方で 7410 番（変更時は指定ポート）への着信が必要です。ルーターでインターネット向けにポートを公開しないでください。

映像送信には Vulkan Video AV1 エンコード対応 GPU が必要です。`vidr` の Vulkan バックエンドが `ash` で `vkCmdEncodeVideoKHR` を実行します。FFmpeg は不要です。

### Windows x64 クライアント

Rust stable（MSVC、1.93 以上）、Visual Studio Build Tools の「C++ によるデスクトップ開発」（Windows SDK を含む）、CMake を用意します。CMake が PATH にない場合は Developer PowerShell で実行してください。SDL2 は同梱ソースから静的ビルドし、dav1d は初回ビルド時に GitHub Releases から取得して SHA-256 を検証します。Windows 標準の curl、tar、certutil を使います。pkg-config や dav1d の手動導入は不要です。

```powershell
git pull --ff-only
cargo run --locked --release --target x86_64-pc-windows-msvc -p axial-rd-client -- 192.168.0.26
```

Windows ではクライアントだけをビルドします。IP は接続先に置き換えてください。

### Linux・macOS クライアント

SDL2 と dav1d の開発ライブラリが必要です。別の端末から以下で接続します。

```bash
cargo run --release -p axial-rd-client
# 別ホストへの接続例
cargo run --release -p axial-rd-client -- workstation --resolution 1920x1080 --fps 60 --bitrate 12000 --stats
```

### 対話モードとベンチマーク

端末で引数なしで起動すると対話モードになります。Enter で現在の接続先へ接続、ホスト名を入力して Enter で接続先を変更できます。`/` で候補を表示、Tab で補完、↑ で履歴を呼び出します。

```text
› /fps 60
› /bitrate auto
› /stats
› /settings
› /server workstation:7410
› /benchmark 10
› workstation:7410
```

`/settings` は現在値と既定値を表示します。`/server HOST[:PORT]` は接続せずに接続先を変更します。`/benchmark [seconds]` は選択中のサーバーへ接続し、指定秒数（1〜300、既定10秒）計測して自動切断します。計測は初回フレーム表示後のクライアント SDL present 間隔で、FPS、間隔の p95 と最大値を出力します。ネットワーク遅延は計測しません。

切断後は設定を保持したままプロンプトに戻ります。Enter で再接続、`/reset` で初期化、`/quit` または Ctrl+D で終了します。履歴と設定はプロセス内だけで保持します。

引数付きや非対話環境では直接接続します。`-i` を付けると初期値を指定して対話モードを開けます。接続先は `HOST[:PORT]`、既定は `127.0.0.1:7410` です。

| オプション | 内容 | 既定 |
|---|---|---|
| `--resolution WIDTHxHEIGHT` | 接続ごとの Viewport 寸法。各辺は 64〜8192 の偶数、合計 16,777,216 画素以下 | 主画面の寸法 |
| `-f, --fps` | 目標 FPS（1〜120） | 30 |
| `-b, --bitrate` | 目標 kbps（100〜100000） | 解像度と FPS から自動計算、上限 12000 |
| `-g, --gop` | キーフレーム間隔（1〜600 フレーム） | 1 |
| `-s, --stats` | 毎秒、表示 FPS と累積フレーム数を端末に出力 | 無効 |
| `--benchmark 10` | 初回表示後にクライアントの SDL present 間隔を計測し、FPS・間隔の p95・最大値を出力して自動切断（1〜300秒） | 無効 |

`--help` で使用例、`--version` でバージョンを表示します。終了コードは正常終了が 0、接続・実行エラーが 1、引数エラーが 2 です。

- Ctrl + Shift + Esc で終了
- Ctrl + Shift + PageUp / PageDown でビットレートを 1000 kbps ずつ増減
- Home、左右の修飾キー、メディアキー、マウスなどを転送。OS が専有するショートカットは転送できない場合があります。

### 通信仕様

対話モードでは `/resolution 1920x1080` で次回接続の解像度を設定し、`/resolution auto` で既定に戻せます。物理出力のモードは変わりません。

Axial 本体、サーバー、クライアントを同じ版に更新してください。TCP で `AXIAL-RD/3 [WIDTHxHEIGHT]` を LF 終端で送ります。`OK AUTH` が返った場合は接続コードを1行で送ります。`OK UDP ID` を受けたら同じサーバーの同じポートに ID だけを UDP で送ります。サーバーは TCP と同じ IP からの ID を確認し、受信元を映像の送信先として登録後、TCP に `OK 幅 高さ` を返します。満席時は `ERR session unavailable` で始まる行を返します。`move X Y`、`key EVDEV down|up`、`button EVDEV down|up`、`scroll X Y`、`ping` は各行に `OK` を返します。座標は左上原点のピクセル、スクロールはステップ単位です。15秒の無通信または `quit` で終了します。

サーバーは予備 Seat のソケットに `session NAME [WIDTHxHEIGHT]` を送り、同名の一時 Viewport を生成して割り当てます。最後の Seat が離れた時点で一時 Viewport を削除します。通常の `create` で作った Viewport は残ります。

残像の切り分けのため、暫定で毎フレームを独立して符号化します。同一ビットレートでは細部の画質が落ちる場合があります。従来の設定は `--gop 60` です。

映像は ID を送信した UDP ソケットで受信します。TCP で `video 30 12000 60` を送ります。順に FPS（1〜120）、CBR の kbps（100〜100000）、GOP 長（1〜600）です。再送するとエンコーダを再起動し、`stop` で映像だけを停止します。`OK 世代番号` はVulkan エンコーダの初期化成功を示します。GPU 初期化失敗時はサーバーのログを確認してください。無操作時も 15 秒以内に `ping` を送ります。

UDP は 1 パケット最大 1200 バイト。先頭に ASCII の `ARD1`、続いて世代番号、フレーム番号、フレーム全体のバイト数、分割位置を各 32 ビットのビッグエンディアンで格納し、残りは AV1 データです。世代ごとにフレーム番号は 0 から始まります。合成済み BGRA は Vulkan の外部メモリで共有し、GPU 上で BT.709 の NV12 に変換します。Axial とサーバーには同一 GPU と OPAQUE_FD 共有、指定サイズの AV1 エンコード対応が必要です。

## Viewport と Seat

Viewport は作業空間の表示範囲、Seat はキーボードやポインターなどの入力をまとめた単位です。複数の Seat で同じ Viewport を操作できます。入力先を割り当てずに Seat だけを確保することもできます。

起動時だけ Seat を検出する GUI 向けに、`preallocated_seats: 2` で予備の入力 Seat を2個公開できます。既定は1です。Viewport の数は制限しません。予約だけでは共有画面は増えません。

予備 Seat を使うには `$XDG_RUNTIME_DIR/axial-pool.sock` に接続し、最初に `claim alice` を改行付きで送ります。`OK reserved-1` などの応答後、未割り当ての状態になります。例えば同じ接続で `create work`、`attach work` を順に送ります。別の Seat からも `attach work` で同じ画面を操作できます。名前は接続中のみ有効です。満席時は接続を閉じ、切断時に Seat を返却します。予約有効時は CLI の `--agent` に `pool` と `reserved-` で始まる名前を使えません。

## Viewport 操作 GUI

GTK 4.8 以降と Python の PyGObject が必要です。`preallocated_seats: 2` で Axial を起動し、Axial 内の端末から実行します。

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. 名前欄に `work` を入力して **Create** で生成します。**List** で既存名を確認し、**Select** で入力先を変えずにプレビューできます。
2. **Attach** で入力先にします。画像をクリックしてキーボードを使います。外部取得用の画面では **Set camera** で左上のワールド座標と倍率を変更できます。
3. もう一つの端末から別名で起動し、同じ `work` に **Attach** すると複数 Seat を試せます。終了時は各 Seat を **Detach** し、不要な画面を **Destroy** します。

固定 Seat を使う場合は `--agent alice` で起動した環境で `python3 tools/viewport.py --socket axial-alice.sock` を実行します。プレビューは確認用で、約 150 ms ごとに最新画像を要求します。

## Computer Use

TTY を切り替えずに試す例です。Vulkan と本人所有・非公開の `XDG_RUNTIME_DIR` が必要です。

```bash
target/debug/axial --headless 1280x720 --duration 120 --capture --agent alice --agent bob -- \
  zenity --text-info --filename=GUIDE.md --width=800 --height=500
```

- 予備 Seat は既定で 1 個です。`preallocated_seats: 0` で予備 Seat 用のソケットを無効にできます。`--capture` は主画面の読み取り専用、`--agent NAME` は追加 Seat と同名の Viewport を作って初期割り当てします。主画面自体に入力する `--agent seat0` はヘッドレス専用で、画面取得も含むため `--capture` と併用できません。
- 各 Seat はウィンドウとアプリの状態を共有します。同じユーザーのプロセスがアクセスできるため、信頼できる環境でだけ有効にしてください。アプリによっては最初の Seat しか認識しません。
- `$XDG_RUNTIME_DIR/axial-NAME.sock` へ Unix ストリームで接続します。主画面名は `seat0`、追加名は英数字・`_`・`-` の 1〜32 文字です。1 Seat につき同時 1 接続です。切断時に押下状態を解放します。
- 1 行 1 要求、改行込み 256 バイト以内です。応答は `OK` に続く値または `ERR` と理由の 1 行です。`capture` の成功時だけ `BGRA8 幅 高さ フレームID` の行と、左上から順に詰めた `幅 × 高さ × 4` バイトが続きます。物理画面での表示完了を保証するものではありません。

| 要求 | 内容 |
|---|---|
| `list` | Viewport 名を空白区切りで取得 |
| `create NAME` | 主画面と同じ寸法の外部取得用 Viewport を作成。割り当ては変更しない |
| `destroy NAME` | 全 Seat を外した外部取得用 Viewport を削除。画面共有も停止する |
| `attach NAME` | 追加 Seat の入力先を選択。物理画面は `Axial-1`、`Axial-2` など |
| `detach` | 入力先を外し、Seat と Viewport は残す |
| `info` | 幅、高さ、ポインタ X Y、カメラ原点 X Y、倍率、フォーカス中のウィンドウ ID（なしは 0） |
| `windows` | ウィンドウごとの `ID,X,Y,幅,高さ` を空白区切りで返す。座標は画面基準、画面外も含む |
| `capture` / `capture NAME` | カーソルを含む合成画像を取得。追加 Seat では未割り当てでも名前を指定でき、入力先は変わらない。読み取り専用ソケットは主画面のみ |
| `view X Y SCALE` | 割り当て先の外部取得用 Viewport のカメラを整数のワールド座標と倍率 0.05〜20 に設定 |
| `move X Y` | 画面内の絶対座標に移動 |
| `button 272 down` / `button 272 up` | evdev マウスボタン。左は 272、右は 273 |
| `key 30 down` / `key 30 up` | evdev キー。30 は A |
| `scroll DX DY` | 水平・垂直のホイール刻み数。正は右・下 |

別の端末から仮想画面を取得する最小例です。キーやボタンの押下と解放は同じ接続で送ります。

```python
import os, socket
with socket.socket(socket.AF_UNIX) as sock:
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-alice.sock"))
    with sock.makefile("rb") as stream:
        for cmd in (b"view 0 0 1", b"windows", b"capture"):
            sock.sendall(cmd + b"\n")
            header = stream.readline().decode().split()
            print(*header)
            if header[0] == "BGRA8":
                size = int(header[1]) * int(header[2]) * 4
                pixels = stream.read(size)
                assert len(pixels) == size
                with open("frame.bgra", "wb") as out:
                    out.write(pixels)
```

## 画面を切り替えない検証

ワークスペース全体をビルドする場合は、クライアント用の SDL2 と dav1d の開発ライブラリも必要です。以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

```bash
cargo build --workspace --locked
cargo test --workspace --locked
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LAYER_VALIDATE_SYNC=1
cargo run --locked -p axial-renderer --example offscreen
cargo test --workspace --locked -- --ignored --nocapture
grep -H '^connected$' /sys/class/drm/card*-*/status
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
```

`offscreen` は4K画像の色・透明度・描画順に加え、補間中の矩形の四辺とグリッドの位置を照合します。`shm_tree` は専用ソケットで実際のクライアントを動かし、同期サブサーフェス、再アタッチ、アニメーション中の描画と入力座標、フレーム通知を検証します。ページフリップの完了だけをテスト側から通知します。`control` はヘッドレスで主画面の読み取り制限、Seat ごとの画像・操作の独立性、再接続時のキーとボタンの解放を確認します。

`--probe` は GBM で表示用バッファを2枚確保し、DMA-BUF として Vulkan に取り込んで描画します。再取得した各バッファに色の異なる非対称な矩形を描き、読み戻して全画素を照合します。DRM にも同じ2枚を登録し、カーネルから読み戻した形式、寸法、modifier、pitch、offset を照合します。モード変更や画面への表示は行いません。`card2` と `DP-5` は直前の `grep` で確認した名前に置き換えてください。

## TTY での表示確認

別の TTY にログインし、一般ユーザーでリポジトリのルートから起動します。ここではリポジトリの設定例を直接読み込み、120秒で自動終了します。

```bash
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

**Home + Enter** で端末を開けます。既定の端末は Konsole です。**Mod + Q** で端末を閉じても Axial は動作を続けます。**Ctrl + Alt + Esc** で Axial を終了します。`--config` を省くとユーザーの設定、`--duration` を省くと時間制限なしで起動します。

サイズ変更を試す場合は、次のように Zenity のテキスト表示を起動できます。`--` の後に指定したクライアントを閉じると Axial も終了します。

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- \
  zenity --text-info --filename=GUIDE.md --width=800 --height=600
```

### アニメーションの手動確認

1. ウィンドウの角にカーソルを置き、Mod を押して縮小と背景のグリッドを確認します。
2. ホイールを回し、カーソル下の角が動かずに倍率だけが変わることを確認します。
3. Mod + 矢印で移動してから Mod を離し、移動先で 100% に戻ることを確認します。
4. Mod + Alt を押したままマウスをゆっくり左右に動かし、片側の辺だけがグリッド線ごとに移動することを確認します。離した瞬間にもう一度ずれないことも確認します。

Mod キーとグリッドの既定値は `--print-config` で確認できます。`--` の前に `--mod home --grid 64x48` を加えるか、環境変数 `AXIAL_MOD` と `AXIAL_GRID` を設定します。コマンドラインの指定を優先します。キー名は `super`、`leftsuper`、`rightsuper`、`home`、`capslock`、または Linux evdev キーコードの数値（例 `102` は Home）が使えます。

### 2ウィンドウでの確認

次の例では、片方をクリックして Mod + Ctrl でマウスを動かし、選んだ方だけが画面上にとどまることを確認できます。続けて Alt も押し、リサイズが加わることを試してください。

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- sh -c '
    zenity --text-info --filename=GUIDE.md --width=800 --height=600 &
    zenity --text-info --filename=axial-architecture.md --width=640 --height=480
    wait'
```

Zenity を左上から中央、右端、右下へ移動し、背景に別の画面の断片が出ないか、ウィンドウやポインタが途中で切れないかを確認します。サイズ変更、クリック位置、静止後と終了時の応答も確認してください。2台接続時は `--output` を変更して1台ずつ試します。`--hz 30` と `--hz 60` の違いを調べるときは同じ出力で比較してください。周波数だけでは DSC の有無は判定できません。

## 4K で画面が帯状に崩れる場合

RTX 4070 SUPER では、Vulkan が確保した画像を直接 KMS に渡すと、GPU で全画素が一致していても実画面では左上以外が崩れる例がありました。[Gamescope の類似報告](https://github.com/ValveSoftware/gamescope/issues/2309)を参考に、GBM に `SCANOUT | RENDERING` を指定して確保したメモリに Vulkan で直接描画します。起動ログの `GBM scanout` 2行で使用した配置とバイト数を確認できます。実表示の判定には TTY での確認が必要です。
