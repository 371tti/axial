# Axial 利用ガイド

[Axial の概要](README.md) · [設定例](config.yaml) · [設計仕様](axial-architecture.md) · [Wayland API](wayland-api.md)

| やりたいこと | 参照先 |
|---|---|
| 初めて起動する | [ビルドと起動](#ビルドと起動) · [ログイン画面に登録](#ログイン画面から起動) |
| ウィンドウを動かす | [基本操作](#操作) · [検索と配置](#wmc) · [複数のモニター](#複数の物理出力) |
| 環境を整える | [設定とショートカット](#設定) · [日本語入力](#キーボードと日本語入力) · [シェル](#シェルとアプリの起動) |
| 画面を共有する | [Discord](#discord-で画面を共有する) · [リモートデスクトップ](#リモートデスクトップ) |
| Viewport を追加・操作する | [操作 GUI](#viewport-操作-gui) · [Computer Use](#computer-use) |
| 描画を検証する | [画面を切り替えない検証](#画面を切り替えない検証) · [実機確認](#tty-での表示確認) · [4K の表示崩れ](#4k-で画面が帯状に崩れる場合) |

## ビルドと起動

以下のコマンドはリポジトリのルートで実行します。

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libgbm（`gbm_bo_create_with_modifiers2` 対応）、libseat、libinput、libevdev、libudev、libdbus-1、xkbcommon、Cairo、pkg-config が必要です。

```bash
cargo build --locked -p axial -p axial-rd-server
target/debug/axial --check-config --config ./config.yaml
```

**実画面で試す場合**は別の TTY にログインし、一般ユーザーで `./run.sh` を実行します。Alacritty が開いたら、Super を押しながらマウスを動かして表示範囲を移動してみてください。**Ctrl + Alt + Esc** で終了します。

**現在のデスクトップを維持する場合**は、次のコマンドで画面に表示せずに30秒間起動できます。

```bash
target/debug/axial --headless 1280x720 --duration 30
```

**描画統計**は `./run.sh --stats -- alacritty` で各 Viewport の左上に表示できます。直近の合成フレームと物理 PageFlip の ID、件数、CPU・GPU 時間、再描画理由を表示します。ヘッドレスや仮想画面では物理表示時刻は `N/A` です。静止中は計測のために再描画しません。

**画面ロック**は `ext-session-lock-v1` 対応の外部クライアントを Axial 内から起動します。ロックの対象は物理画面とその入力です。物理画面の共有は終了し、解除後は選び直す必要があります。**独立 Viewport への RD 接続・画面共有と個別ウィンドウの配信はロック中も続きます。** 同じ World を操作するため、RD での変更は手元にも反映されます。共有を残したくない場合は、ロック前に配信やサーバーを停止してください。認証はロッククライアントが担当します。クライアントが異常終了しても解除されないため、初回の実機確認は作業を保存したテスト用セッションで行ってください。

自動ロックのタイミングは Shell または外部のアイドル監視クライアントで設定します。`ext-idle-notify-v1` は Seat ごとに通知します。動画などが `idle-inhibit` を要求していても、対象が完全に隠れると抑止を解除します。入力専用の通知と手動ロックには影響しません。

### run.sh で起動

`./run.sh` はビルド後、利用可能な最初の DRM カード上の接続画面を自動選択して Alacritty を開きます。画面ごとに画素数が最大のモードの中から最高 Hz を選び、検出順に左から右に並べます。端末を閉じるか **Ctrl + Alt + Esc** で終了します。出力名、Hz、実行秒数の順に指定できます。秒数を省くと時間制限はありません。

```bash
./run.sh DP-5 60 30
./run.sh DP-5 60 120 --agent alice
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

物理キーボードの **Ctrl + Alt + F1〜F12** で対応する TTY に切り替えます。たとえば `tty3` で起動した場合、**Ctrl + Alt + F4** で移動し **Ctrl + Alt + F3** で戻れます。復帰後にウィンドウが残り、Ctrl や Alt が押しっぱなしにならずに文字入力できることを確認してください。RD やエージェントからはホストの TTY を切り替えられません。

**Mod は既定で左右どちらの Super キーでも使えます。** 左クリックでウィンドウにフォーカスします。Mod を押したままマウスを動かすと、カーソルの画面座標を固定して操作します。ボタンを押す必要はありません。

| キー | 動作 |
| --- | --- |
| Mod + ホイール | カーソル位置を中心にズーム |
| Mod + 矢印 | Viewport をグリッド単位でパン |
| Mod + Ctrl + 矢印 | フォーカス中のウィンドウを運ぶ。位置を Viewport と同量動かし、画面上の位置を維持 |
| Mod + Alt + 矢印 | フォーカス中のウィンドウをグリッド単位でリサイズ |
| Mod + Ctrl + Alt + 矢印 | その方向のウィンドウへフォーカスを移し、カメラを表示に必要な最小量だけ動かす |
| Mod + Shift + 矢印 | Viewport を次のウィンドウ境界までパン |
| Mod + Ctrl + Shift + 矢印 | フォーカス中のウィンドウを次の境界まで運ぶ |
| Mod + Alt + Shift + 矢印 | フォーカス中のウィンドウを次の境界までリサイズ |
| Mod + Ctrl + Alt + Shift + 矢印 | 完全に隠れた候補を除いて方向フォーカスし、カメラを表示に必要な最小量だけ動かす |

- マウス移動は固定グリッド単位です。動いた量を軸ごとに累積し、操作中から最寄りのマスにスナップします。タイトルバーのドラッグにも適用します。ズーム倍率を変えても論理上のマスの大きさは変わりません。
- Shift 付きのパンと同伴移動は進行方向側の辺同士を合わせます。Shift 付きリサイズでは動かす辺から候補の両辺を探します。候補は最小化されていない通常ウィンドウと物理 Viewport（現在の Viewport を含む）です。操作対象自身は候補から除きます。直交方向に重なる候補のうち、進行方向で最も近い境界にスナップし、候補がなければ動きません。
- Shift 付きで運ぶ操作は、移動先で正の面積が重なる最前面の通常ウィンドウと位置だけを交換します。カメラは実際に生じた移動分だけ追従し、連鎖的な交換はしません。
- Alt の矢印リサイズでは、左右・上下の各軸で片方の辺を固定します。各軸で最初に成功した拡張が、Mod を離すまでその軸の動かす辺を決めます。Alt や Shift を切り替えても辺の選択を保ち、逆向きのキーで縮小できます。左を押したまま右を押すと右辺を固定して縮み、上を押したまま下を押すと下辺を固定して縮みます。サイズ制約で拡張に失敗したキーは辺を選びません。Esc による取り消しはありません。
- 矢印の方向フォーカスは、現在のウィンドウ中心からその方向の半平面にある候補を選びます。直交方向に重なる候補を優先し、その中で進行方向の辺までの距離、直交方向の中心距離、重なり順（前面優先）、ID の順で決めます。
- 矢印キーは押した時点で操作し、長押しで遅延後にリピートします。横軸と縦軸は独立して進み、同じ軸の両方向を押すと後から押した方向を優先します。修飾キーの変更だけでは操作せず、次のリピートから新しい組み合わせを使います。方向フォーカスでは、Shift なし・ありのどちらもカメラを表示に必要な最小量だけ動かします。Shift 付きは完全に隠れたウィンドウを候補から除きます。
- 方向フォーカスは `shortcuts.focus` と `shortcuts.focus_visible` で個別に割り当てられます。マウスの固定移動とリサイズを組み合わせる `shortcuts.carry_resize` とは独立しています。
- 複数 Seat が同じ Viewport を操作する場合、Window とカメラの配置は共有されます。修飾キーやキーリピートなどの入力状態は Seat ごとに独立し、操作は届いた順に最新の配置へ適用されます。
- マウス操作は従来どおりです。Mod + マウス移動で Viewport を移動し、Ctrl で運ぶ、Alt でリサイズ、Ctrl + Alt で移動とリサイズを同時に行います。マウスリサイズは操作中からグリッド単位で、横と縦の移動量を別々に累積します。枠のドラッグにも適用し、アプリの最小・最大サイズを優先します。
- Mod + 0 で Viewport をリセット、Mod + H で最小化、Mod + Tab で復元、Mod + Q で閉じます。

Mod を押すとカーソルを中心に一時的に縮小し、ウィンドウの背面に薄いグリッドを表示します。ホイールで倍率を調整した後も、Mod を離すと移動先のカーソル直下の地点を保って 100% に戻ります。

Mod を押している間は、離したときに戻る Viewport の範囲を青い枠で表示します。他の Viewport はオレンジの枠と左上の名前で表示します。枠はウィンドウの上にも見え、入力を妨げません。

### WMC

| キー | 操作 |
|---|---|
| **Mod + M** | `move`。対象までカメラを移動します。ウィンドウの位置とサイズはそのままです。 |
| **Mod + C** | `call`。現在の Viewport にウィンドウを呼び出します。カメラは動きません。 |

長押しでキーをリピートします。Shift + ←/→・Home/End で範囲選択、Ctrl + A で全選択、Ctrl + ←/→・Backspace/Delete で単語単位の移動・削除ができます。Ctrl + C/X/V は操作中の Seat のクリップボードを使います。Ctrl + Z/Y で取り消しとやり直しができます。`foo_bar#12` のような名前も入力でき、補完時には名前を引用符で囲みます。

**Ctrl + /** で空欄からも開けます。すべての起動キーでコマンド名を含めた全文を編集できます。**↑ ↓** は Seat ごとの実行履歴、**Tab / Shift + Tab** は同じ検索結果の順送りと逆送りです。**Enter** でプレビューを適用、**Esc** で取り消します。候補が1件でも検索文字列だけでは実行しません。

例えばブラウザと端末を左右に並べるには、**Mod + C** → `fire` → **Tab** → `|` → `alac` → **Tab** → **Enter** と入力します。名前が同じ場合はタイトルと ID で区別できます。検索には `name:`、`title:`、`proc:`、`app:`、`type:dialog`、`pid:`、`tag:`、`#12` も使えます。空白区切りで条件を絞り込み、空白を含む値は `name:"Visual Studio Code"` のように囲みます。

| Call の入力例（ID は例） | 配置 |
|---|---|
| `Firefox#12` | Viewport のグリッド領域に広げる |
| `Code#37 \| (Firefox#12 / Alacritty#24)` | 左にエディタ、右上にブラウザ、右下に端末 |
| `Code#37:4 \| _:2 \| Firefox#12` | 左を4マス幅、間を2マス空け、残りを右に配分 |
| `Firefox#12 + Alacritty#24` | 同じ矩形に重ね、端末を前面にする |

異なる演算子は括弧で分けます。緑の枠は Viewport です。最小サイズにより右や上にはみ出す部分もプレビューに表示します。対象や制約が変わって適用が拒否されたら、更新された配置を確認して再度 **Enter** を押します。

起動キーと初期入力は [config.yaml](config.yaml) の `shortcuts.wmc` で指定します。入力操作・配色・履歴件数は [wmc.yaml](wmc.yaml) を `~/.config/axial/wmc.yaml` に置くと、次回 WMC 起動時に読み込みます。`palette_file` を使う場合は共有する色の個別指定を削除してください。

## 複数の物理出力

出力指定を省略すると自動選択します。`--output` だけなら対象の1台を最高解像度・最高 Hz で起動します。`--hz` は希望の Hz を推奨解像度で探します。主画面と追加画面を指定する例です。端子名は実機に合わせます。

```bash
target/debug/axial --output DP-5 --hz 60 --secondary DP-2 30 3840 0 --duration 120
```

`--secondary 端子名 Hz X Y` は繰り返し指定できます。X、Y は追加画面の左下を示す World 座標です。右と上が正で、負の座標も使えます。中央のグリッド領域が最寄りの交点に揃います。主画面と同じ領域を見る場合は `0 0` を指定します。各画面は独立した表示周期とバッファを使います。

初期配置は主画面から指定順に右へ並びます。実画面の位置は `wlr-randr --output DP-6-Viewport --pos 0,-2160` のように変更できます。負の Y は上側です。同じセッションで再接続しても位置を保持します。カメラの位置は変わりません。表示モードの変更には対応していません。

すべての物理画面で seat0 を共有し、ポインタを上下左右の接している辺から移すと移動先のカメラを Mod で操作できます。操作中と Grab 中は移動しません。パネルとそのポップアップは Shell が指定した出力に表示します。出力を省略した場合は主画面に表示します。画面共有は出力ごとに選べます。端子を外すと Viewport を保持したまま wl_output を解除し、パネルとその出力の画面共有を閉じます。再接続したら、共有先を選び直してください。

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

**保存すると自動で反映される項目** は `shortcuts`、`terminal`、`animation`、`thumbnail_fps` です。キーやボタンを押している間は、すべての Seat で離すまで反映を待ちます。ほかの項目も変更した場合はファイル全体の反映に再起動が必要です。設定に誤りがある場合は現在の設定を維持し、理由を標準エラーに出します。

`--config` で指定したファイルも対象です。起動後に設定ディレクトリを作成した場合や、シンボリックリンクの参照先だけを更新した場合は、Axial 本体の PID に `kill -HUP <PID>` を送ると読み直せます。

ファイルがなくても既定値で動作します。`--print-config` で既定の設定例を表示し、`--check-config --config ./config.yaml` で任意のファイルを画面切り替えなしで検証できます。グリッドと Mod はコマンドライン、環境変数、YAML の順で優先します。

変更する項目だけを書けます。例えば、端末を開くキーを **Mod + Enter**、リサイズを **Mod + Shift**、方向キーを **J / L / I / K** にする設定です。

```yaml
terminal: [konsole, --separate]
shortcuts:
  terminal: Mod+Enter
  resize: Mod+Shift
  carry_resize: Mod+Ctrl+Shift  # マウスの固定移動とリサイズ
  focus: Mod+Ctrl+Alt           # 方向フォーカス
  focus_visible: Mod+Ctrl+Alt+Shift # 完全に隠れた候補を除く方向フォーカス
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

移動・ズーム・リサイズ・ウィンドウの表示と最小化に共通の曲線を使います。設定を変更すると、進行中のアニメーションは目標位置で完了し、次の操作から新しい設定を使います。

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

YAML の `shell: []` を `shell: [noctalia]` に変更すると起動時に実行します。既定の `[]` では起動しません。端末と同様に引数を配列で指定し、シェルが終了しても Axial は動作を続けます。パネル用に wlr-layer-shell と wp_viewporter、出力情報用に xdg-output、タイトルとアプリ ID の一覧用に ext-foreign-toplevel-list を提供します。

Noctalia 5.7.0 で画面外や最小化中のウィンドウもタスクバーから選ぶには、タスクバーの設定で `show_all_outputs = true` を指定します。選択すると対象の位置までカメラが移動します。この版では RD の追加画面にもバーを表示できますが、操作できるポインタは最初の Seat に限られます。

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

起動するアプリには Axial の Wayland 接続を渡し、ユーザーのプロファイル設定を引き継ぎます。従来の専用ディレクトリを自動変更・削除しません。

GPU 共有に必要な機能がある環境では linux-dmabuf を公開します。対応形式は単一プレーンの ARGB8888 と XRGB8888 です。アプリが選ぶ描画方式はアプリやドライバにも依存します。動作比較には `es2gears_wayland -info` と `GSK_RENDERER=cairo zenity --info` を使えます。

### VS Code や Edge が別のデスクトップに開く場合

VS Code と Edge Dev は、同じプロファイルを使用中のプロセスに新規ウィンドウの要求を転送することがあります。表示先はそのプロセスが接続中の Wayland サーバーです。たとえば、サーバーを A → B の順に起動し、最初に B でアプリを開くと、A から `--new-window` を付けて起動しても B に開きます。

両方のセッションで同時に使う場合は、Axial 内の端末から別のプロファイルを指定します。次の例では起動ごとに一時プロファイルを作成します。

```sh
code --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/code.XXXXXXXX")" .
microsoft-edge-dev --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/edge.XXXXXXXX")" about:blank
```

この方法で表示できたら、普段の設定を使うには別セッションの同じアプリを終了してから、Axial で通常どおり起動します。一時プロファイルには普段の設定やログイン状態は引き継がれません。

### 画面外のプレビュー

`thumbnail_fps: 5` で Mod 中に他の Viewport にも映らない Window を画面下に縮小表示します。前面から横一列に収まる分を表示します。最後にコミットされた Surface を合成し、画面下の一覧やズームアウト時の等倍枠外にだけ見える Window のフレーム通知を毎秒最大5回に抑えます。合成速度は変わりません。自力で描画するアプリの更新は制限しません。`0` は追加の更新要求なし、既定の `null` は一覧を非表示にし、枠外も通常頻度で更新します。

## Discord で画面を共有する

Arch Linux では次のパッケージを入れ、PipeWire と WirePlumber が動作しているユーザーで起動します。

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
AXIAL_PORTAL=1 ./run.sh DP-5 60
```

他のセッションの Discord を終了し、Axial 内の端末から `discord --ozone-platform=wayland` を起動します。Discord の画面共有で「全画面」を選んだら、共有する **Viewport を一つ** 選びます。実画面は登録時のコネクター名に `-Viewport` が付きます。例えば `DP-5-Viewport`、`HDMI-A-1-Viewport` です。ヘッドレスの主画面は `Axial-1` です。例えば `./run.sh DP-5 60 --agent alice --agent bob` では `Axial-view-alice` と `Axial-view-bob` も選べます。仮想 Viewport にも通常の `wl_output` と Shell を提供します。

配信中は Portal のフレーム要求に合わせて、選択したカメラで合成した結果を更新します。取得先が DMA-BUF なら GPU 内でコピーします。`wl_shm` では実画面に提出した画像は各出力のページフリップ、カーソル除外など取得専用の画像は GPU 完了に合わせて読み戻します。ウィンドウ共有に対応した Portal では、対象ウィンドウの本体とサブサーフェスだけを取得できます。別ウィンドウが手前に重なっても映りません。

`run.sh` は専用 D-Bus で [Portal 設定](session/xdg-desktop-portal/axial-portals.conf) と [Viewport 選択設定](session/xdg-desktop-portal-wlr.ini) を読みます。`AXIAL_PORTAL=1` は wlr 未導入時にエラー終了し、`AXIAL_PORTAL=0` は専用バスを無効にします。独自ソケット用の `--capture` は Discord には不要です。

**PrintScreen**（SysRq / Print）で `grim` が操作中の Viewport の PNG を保存します。保存先は `GRIM_DEFAULT_DIR`、XDG の画像フォルダ、作業ディレクトリの順です。撮影用に Axial が起動した grim にだけ専用の Wayland 接続を渡します。`run.sh` は grim または wlr があれば `--screencopy` を付けます。バイナリを直接起動するときは明示してください。

動画が止まる場合は `AXIAL_CAPTURE_TRACE=1 ./run.sh DP-5 60 2>capture.log` で起動します。`screencopy request` と `screencopy ready` の繰り返し、Viewport 番号、時刻の進みを確認できます。ログに画像は記録しません。

共有先が出ない場合は Axial の端末で以下を実行します。ビット 1 はモニター、ビット 2 はウィンドウの共有を示します。両方に対応していれば `u 3` です。

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

## リモートデスクトップ

[RD](docs/remote-desktop.md) にはホスト側で Vulkan Video の AV1 ハードウェア符号化、クライアント側で AV1 ハードウェア復号が必要です。Linux クライアントは Vulkan Video、Windows クライアントは D3D11 Video を使います。Windows のビルドには Rust の MSVC ツールチェーン、Visual Studio の C++ ビルドツール、Windows SDK を用意してください。Slang は Windows クライアントには不要です。

1. ホストで初回登録またはパスワード変更時に `cargo run -p axial-rd-server -- passwd alice` を実行します。登録済みなら再設定は不要です。自動起動するには `~/.config/axial/config.yaml` に次を設定し、Axial を再起動します。

   ```yaml
   capture: true
   rd_server: 192.168.1.10
   ```

   ホストの待受 IP を指定します。`127.0.0.1` は同じ PC 内、`0.0.0.0` は全 IPv4 インターフェイスで待ち受けます。既定の `rd_server: null` では自動起動しません。手動で起動する場合だけ Axial の起動後に `cargo run -p axial-rd-server -- 192.168.1.10` を実行します。

   `./run.sh` と `./install.sh` は本体とサーバーを一緒にビルドします。自動起動したサーバーは Axial と同時に終了します。

2. クライアントからサーバーのアドレスを指定します。初回は双方の SHA-256 が一致することを確認してから `yes` を入力します。

   ```sh
   cargo run -p axial-rd-client -- alice@192.168.1.10 --list
   cargo run -p axial-rd-client -- alice@192.168.1.10 --probe --size 1920x1080
   cargo run -p axial-rd-client --release -- alice@192.168.1.10 --size 1920x1080
   cargo run -p axial-rd-client --release -- alice@192.168.1.10 --viewport DP-5-Viewport --view-only
   ```

**手元に戻るには Ctrl + Alt + Esc** を押します。接続を維持したまま最小化し、ウィンドウを選び直すと全画面に戻ります。切断するには最小化後にタスクバーなどからウィンドウを閉じます。

全画面の対話接続では、マウスやトラックパッドの相対移動量をリモートに送ります。Windows では前面にある間、左右の Windows キーをそれぞれ接続先の Super キーとして扱い、Alt + Tab や Alt + F4 も接続先に送ります。OS や WM が予約するキー、入力の専有を許可しない環境では一部の操作が手元に残ります。手元も Axial の場合は本体をあわせて更新してください。旧版では Ctrl + Alt + Esc で手元の Axial が終了します。

既定は画質優先です。GPU の最高品質レベルで AV1 を符号化し、帯域が足りないときは更新頻度を下げます。既存の `rd.yaml` に設定が残っていても、次の指定でこの接続だけ最高画質を選べます。

```sh
cargo run --release -p axial-rd-client -- alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
```

| クライアント指定 | 範囲と効果 |
|---|---|
| `--bitrate` | 500K〜500M bps。整数の bps、K、M を指定。送信待ちが増えると目標値を下げ、解消後は接続したまま指定値まで戻します。 |
| `--fps` | 1〜240。更新頻度の上限。同じ帯域なら下げると 1 枚に使えるデータ量が増えます。 |
| `--max-q-index` | 1〜220。1 で最高画質に固定します。動きの多い画面で遅い場合は 48 などに上げると、帯域に応じて圧縮を強められます。 |

AV1 は直近のキーフレームから差分を圧縮します。最高画質でも 8 bit・4:2:0 のため、細い色文字にはにじみが残る場合があります。拡大縮小によるぼやけを避けるには `--size` で表示先と同じ解像度を指定してください。

指定は今回の接続だけに適用します。省略した項目はサーバーの `rd.yaml` から引き継ぎます。`--stats` の `video received` は受信が完了した映像の fps と Mbps です。静止時は新しい映像が届かないため表示も止まります。相対移動への変更に伴い、Axial 本体・RD サーバー・クライアントを一緒に更新してください。

`--probe` は制御の往復時間を表示し、最初のフレームを GPU で復号・色変換して切断します。通常接続ではウィンドウを閉じると切断します。既定では独立した一時 Viewport を作り、`--viewport` で既存のカメラを共有します。`--view-only` を付けると Seat を消費しません。手動起動で待受 IP を省略すると 127.0.0.1 を使用します。既定は UDP 4433 です。`~/.config/axial/rd.yaml` の `port` を変更した場合はクライアントにも `--port` を指定してください。サーバーの鍵を交換したときだけ、交換を確認したうえで同じ接続先に `--forget` を指定し、次回の接続で照合し直します。

映像が出ない場合は、同じ解像度で `--probe` を実行し、ウィンドウを開かずに復号できるか確認します。画像は保存しません。成功したら `--probe` を `--stats` に替えて実際の表示を確認します。`video GPU` に使用中の GPU が出ます。

- Windows の `probe: D3D11 AV1` は画面中央の最大 64×64 ピクセルで、復号後の YUV と変換後の RGB の値域を示します。YUV がすべて 0 なら診断は失敗します。
- Linux の `probe: decode status` は画面全体から 64×64 点を抜き取り、YUV と RGB の値域を示します。ドライバーが復号ステータスの取得に対応しない場合は `unsupported` と表示します。

入力が遅い場合は対話接続に `--stats` を追加します。例として `cargo run -p axial-rd-client --release -- alice@192.168.1.10 --stats` で接続し、ポインタを数秒動かします。入力中は約 1 秒ごとに端末に `input 番号 queued=待ち件数 total=累積入力数` と同じ番号の `acknowledged` が出ます。後者はサーバーが Seat への入力処理を終えるまでの往復時間です。アプリの応答や画面更新までの時間は含みません。

`rd.yaml` には次の値を指定できます。省略時はこの例の値になります。`stats: true` にすると映像送信中に FPS、現在の目標値 `target`、実際の UDP 送信量 `UDP`、直近のパケット損失数 `lost`、累積送信見送り数 `dropped`、送信前の待ち量 `queue`、往復時間、累積 CPU 時間を出力します。静止画面やカーソルだけの更新では、通信量が目標値を大きく下回ることがあります。

```yaml
port: 4433
fps: 60
bitrate: 100000000
max_q_index: 1
stats: false
```

## Viewport と Seat

Viewport は作業空間の表示範囲、Seat はキーボードやポインターなどの入力をまとめた単位です。複数の Seat で同じ Viewport を操作できます。入力先を割り当てずに Seat だけを確保することもできます。

起動時だけ Seat を検出する GUI 向けに、`preallocated_seats: 2` で予備の入力 Seat を2個公開できます。既定は1です。Viewport の数は制限しません。予約だけでは共有画面は増えません。

予備 Seat を使うには `$XDG_RUNTIME_DIR/axial-pool.sock` に接続し、最初に `claim alice` を改行付きで送ります。`OK reserved-1` などの応答後、未割り当ての状態になります。例えば同じ接続で `create work`、`attach work` を順に送ります。別の Seat からも `attach work` で同じ画面を操作できます。名前は接続中のみ有効です。満席時は接続を閉じ、切断時に Seat を返却します。予約有効時は CLI の `--agent` に `pool` と `reserved-` で始まる名前を使えません。

既定の `capture: true` では、同一ユーザーの取得用ソケット `$XDG_RUNTIME_DIR/axial-views.sock` が開きます。`capture: false` で無効化できます。`--capture` と `--no-capture` は起動時に設定を上書きします。コマンドは改行で区切ります。

- `list` は `OK` に続けて Viewport 名を返します。
- `create work 1920x1080` は一時 Viewport を作成し、`open work` は既存のカメラと解像度を共有します。どちらも成功時は先頭の 1 バイト `F` とともに `SCM_RIGHTS` で Wayland 接続を渡し、続けて `ID wl_output名 幅x高さ` の行を返します。失敗時は `ERR` で始まる行を返します。
- 受け取った接続では選んだ画面だけが見えます。`ext-image-copy-capture-v1` で取得し、使い終わったら接続を閉じます。入力が必要な場合だけ別途 Seat を借りて `attach work` します。一時 Viewport は最後の閲覧・録画と Seat の利用が終わると消えます。Window は残ります。

## Viewport 操作 GUI

GTK 4.8 以降と Python の PyGObject が必要です。`preallocated_seats: 2` で Axial を起動し、Axial 内の端末から実行します。

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. 名前欄に `work` を入力して **Create** で生成します。**List** で既存名を確認し、**Select** で入力先を変えずにプレビューできます。
2. **Attach** で入力先にします。画像をクリックしてキーボードを使います。**Set camera** で操作先の Viewport の左下を World 座標で指定できます。
3. もう一つの端末から別名で起動し、同じ `work` に **Attach** すると複数 Seat を試せます。終了時は各 Seat を **Detach** し、不要な画面を **Destroy** します。

固定 Seat を使う場合は `--agent alice` で起動した環境で `python3 tools/viewport.py --socket axial-alice.sock` を実行します。プレビューは確認用で、約 150 ms ごとに最新画像を要求します。

## Computer Use

TTY を切り替えずに試す例です。Vulkan と本人所有・非公開の `XDG_RUNTIME_DIR` が必要です。

```bash
target/debug/axial --headless 1280x720 --duration 120 --agent alice --agent bob -- \
  zenity --text-info --filename=GUIDE.md --width=800 --height=500
```

- 予備 Seat は既定で 1 個です。`preallocated_seats: 0` で予備 Seat 用のソケットを無効にできます。既定の `seat0` ソケットは主画面の読み取り専用、`--agent NAME` は追加 Seat と同名の Viewport を作って初期割り当てします。主画面自体に入力する `--agent seat0` はヘッドレス専用で、画面取得も含みます。
- 各 Seat はウィンドウとアプリの状態を共有します。同じユーザーのプロセスがアクセスできるため、信頼できる環境でだけ有効にしてください。アプリによっては最初の Seat しか認識しません。
- `$XDG_RUNTIME_DIR/axial-NAME.sock` へ Unix ストリームで接続します。主画面名は `seat0`、追加名は英数字・`_`・`-` の 1〜32 文字です。1 Seat につき同時 1 接続です。切断時に押下状態を解放します。
- 1 行 1 要求、改行込み 256 バイト以内です。応答は `OK` に続く値または `ERR` と理由の 1 行です。`capture` の成功時だけ `BGRA8 幅 高さ フレームID` の行と、左上から順に詰めた `幅 × 高さ × 4` バイトが続きます。物理画面での表示完了を保証するものではありません。

| 要求 | 内容 |
|---|---|
| `list` | Viewport 名を空白区切りで取得 |
| `create NAME` | 主画面と同じ寸法の外部取得用 Viewport を作成。割り当ては変更しない |
| `destroy NAME` | 全 Seat を外した外部取得用 Viewport を削除。画面共有も停止する |
| `attach NAME` | 追加 Seat の入力先を選択。物理画面は `DP-5-Viewport` など |
| `detach` | 入力先を外し、Seat と Viewport は残す |
| `info` | 幅、高さ、ポインタ X Y、Viewport 左下の World 座標 X Y、一時的な倍率、フォーカス中のウィンドウ ID（なしは 0） |
| `windows` | ウィンドウごとの `ID,X,Y,幅,高さ` を空白区切りで返す。座標は画面基準、画面外も含む |
| `capture` / `capture NAME` | カーソルを含む合成画像を取得。追加 Seat では未割り当てでも名前を指定でき、入力先は変わらない。読み取り専用ソケットは主画面のみ |
| `view X Y` | 割り当て先の Viewport 左下を整数の World 座標で指定。中央のグリッド領域を最寄りの交点に揃える |
| `move X Y` | 画面内の絶対座標に移動 |
| `motion DX DY` | Seat に相対移動量を送信。右・下が正で小数も指定可能 |
| `button 272 down` / `button 272 up` | evdev マウスボタン。左は 272、右は 273 |
| `key 30 down` / `key 30 up` | evdev キー。30 は A |
| `scroll DX DY` | 水平・垂直のホイール刻み数。正は右・下 |

別の端末から仮想画面を取得する最小例です。キーやボタンの押下と解放は同じ接続で送ります。

```python
import os, socket
with socket.socket(socket.AF_UNIX) as sock:
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-alice.sock"))
    with sock.makefile("rb") as stream:
        for cmd in (b"view 0 0", b"windows", b"capture"):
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

以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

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
