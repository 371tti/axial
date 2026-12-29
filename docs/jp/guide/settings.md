# 設定とデスクトップ環境

[English](../../en/guide/settings.md) · [利用ガイド](../guide.md)

[設定画面](#設定画面) · [設定ファイル](#設定ファイルの選び方) · [コマンド一覧](#コマンドの使い分け) · [保存時の反映](#セッションの設定)

[物理入力の Seat](#物理入力の-seat) · [キーボードと日本語入力](#キーボードと日本語入力) · [DMS](#dux-modular-shelldmsの設定例) · [X11](#x11-アプリを使う) · [複数画面](#複数の物理出力)

<!-- Keep section IDs stable for links from Axial Settings. See ../../README.md. -->
## 設定画面

**Super + /** → `settings` → **Enter** で開きます。Mod を変更している場合は Super の代わりにそのキーを使います。端末の `axial settings` やアプリ一覧の **Axial 設定** からも開けます。

<img src="../../assets/screenshots/settings.png" width="720" alt="Appearance で枠の色と角の丸みをプレビューしながら調整する設定画面">

同じ Wayland セッションで開く設定画面は一つです。`settings` で編集中のページに戻れます。バージョンやプロジェクト情報は **Info** または端末の `axial info` で確認できます。別のファイルを編集するには、先にウィンドウを閉じて `axial settings --config FILE` を実行します。

メニューで項目を選びます。[**Graphics**](../../assets/screenshots/graphics.png) では右向きの矢印がある行から詳細に進み、左上の戻る矢印で一覧に戻ります。幅の狭いウィンドウではメニューと設定内容を切り替えて表示します。

**Search settings** で項目を検索できます。例えば `Hybrid` と入力して **Enter** を押すと、**Graphics → Scheduling** が直接開きます。

数値はスライダーでも入力欄でも調整できます。**Enter** または別の欄への移動で確定、**Esc** で入力中の変更を取り消します。初期値と異なる項目には、初期値に戻す矢印が表示されます。

右上の **Guide** で、選択中の項目に対応する GitHub の解説を開けます。**Graphics → Shaders** の **Shader guide** は[設定例と Slang 関数の書き方](#枠とグリッドのシェーダー)に移動します。

| 項目 | 設定できること |
|---|---|
| [Appearance](#shell-の配色に合わせる) | **Fixed** ではアクセント色と[非フォーカス枠の色](#非フォーカス枠)を個別に選べます。**Desktop** ではアクセント色が Shell の配色に従います。[角の丸み](#ウィンドウの角丸)も調整できます。色見本や RGB・HEX・HSV・HSL・OKLCH の数値で色を選び、**Copy HEX** で色コードをコピーできます。 |
| [Motion](#アニメーション) | 所要時間と曲線の 4 座標を調整します。プリセットは Default、Linear、Ease in、Ease out、Ease in-out、Overshoot の 6 種類です。上の矢印はクリックするたびに反対側まで動きます。 |
| [Viewport](#ウィンドウの起動サイズ) | グリッドの幅と高さ、Mod 押下時の倍率とグリッドの濃さ、新しいウィンドウのサイズと位置、サムネイルの FPS を指定します。幅と高さには WMC の `resize` と同じ単位が使えます。 |
| [Graphics → Arrange displays](#複数の物理出力) | 接続中の画面を並べ、向きを変更します。 |
| [Graphics → GPU and startup](#複数の物理出力) | 次回起動時の描画 GPU、使用する画面、主画面、リフレッシュレート、World の初期位置を選びます。 |
| [Graphics → Scheduling](#描画の同期) | アプリへの描画通知のタイミングと固定余裕を調整します。画面ごとに同期の有無・周期・優先度を、アプリごとに同期の有無・周期を指定できます。 |
| [Graphics → Shaders](#枠とグリッドのシェーダー) | ウィンドウ枠、Viewport 枠、グリッドに使う Slang ファイルを指定します。相対パスの基準は `config.yaml` のあるディレクトリです。 |
| [Keyboard](#キーボードと日本語入力) | IME、キーボードの配列・モデル・バリアント・オプション、キーリピートの開始時間と毎秒の回数を指定します。回数が 0 ならリピートしません。 |
| [Shortcuts](#ショートカット) | Mod と操作ごとのキーを変更します。移動やフォーカスの欄には修飾キーを、方向キーには各方向のキー名を入力します。 |
| [Input seats](#物理入力の-seat) | Seat の名前と予備数を設定し、機器ごとに専用・共有を選びます。 |
| [Applications](#アプリと起動キー) | 端末、スクリーンショット、[アプリ別の Seat 設定](#single-seat-apps)、アプリ起動・メディア操作・WMC のキー割り当てを変更できます。 |
| [Session](#セッションとシェル) | シェルの起動、補助アプリの権限、X11 アプリ、タイトルバーを設定します。 |
| [Remote access](#リモートアクセス) | 画面取得、RD の待受 IP、MCP の移動時間とタイムアウトを変更できます。 |

### 変更が反映されるタイミング

| 表示 | 操作と反映時期 |
|---|---|
| **15-second preview** | **Arrange displays** の配置・回転と **Scheduling** の設定を **Apply** で一時的に反映します。15 秒以内に **Keep changes** を押すと保存されます。 |
| **Applies when Axial restarts** | 次の Axial 起動時に反映されます。例えば GPU、使用端子、Hz、初期回転が該当します。 |
| **Applies after saving** または表示なし | 通常の設定は操作が止まると自動保存されます。現在のセッションが使うファイルなら、全 Seat でキーとボタンを離すと反映されます。 |

試用中は **Revert** または **Esc** ですぐに戻せます。確認しないまま 15 秒経つか、設定画面を閉じると、Axial が元の設定に戻します。**Apply** を押す前の変更は **Reset** または別のページへの移動で破棄できます。設定ファイルを直接編集した場合、この確認はありません。

<img src="../../assets/screenshots/confirm-settings.png" width="720" alt="設定を戻すまでの残り秒数と Revert、Keep changes のボタン">

色は sRGB の各成分を 0〜1 で保存します。色域外の OKLCH の値は sRGB の範囲に収めて保存します。

**Edit config.yaml** で同じファイルを既定のアプリで開けます。外部の変更は自動で読み直します。未保存の変更と競合した場合は、**Discard edits** で画面の変更を破棄してファイルを読み直せます。

### アプリと起動キー

**Applications** で変更する行を選び、**Apply** で確定します。**Cancel** または **Esc** で編集を取り消せます。登録した割り当てを削除するには、その行を開いて **Remove** を選びます。

- **Terminal** で端末と起動キーを一緒に変更できます。既定の **Mod + Enter** は別の割り当てです。こちらは **Launch and media keys** で変更します。
- **Screenshot editor** では PNG を標準入力から受け取るエディターを指定します。**Save directly** を選ぶと自動保存します。Print Screen に独自コマンドがある場合は、その割り当てが優先されます。
- **Launch and media keys → Add** でキー名（例 `Mod+E`）を入力します。**Launch** では実行ファイル名の先頭を入力すると候補が表示されます。引数は `foot --title "My terminal"` のように書き、空白を含む引数や `#` から始まる引数は引用符で囲みます。シェルによる展開はありません。**Media** で音量や再生操作を選べます。**Unbind** でメディアキーの既定動作を無効にできます。
- **Command palette → Add** では起動キーと、パレットを開いたときの入力内容を指定します。**Move** などの候補を選ぶと、続けて対象を入力できるよう末尾に空白が入ります。

## 設定ファイルの選び方

保存先は `$XDG_CONFIG_HOME/axial/` です。未設定または相対パスの場合は `~/.config/axial/` を使います。必要なファイルだけ作成してください。各ファイルは省略した項目を既定値で補います。

| ファイル | 設定する内容 | 読み込むタイミング |
|---|---|---|
| [config.yaml](../../../config.yaml) | 出力、入力、Seat、Shell、画面取得、RD・MCP、WM の操作と描画 | セッション開始時。一部は保存時にも反映 |
| [wmc.yaml](../../../wmc.yaml) | パネルのキーと履歴、パネルと名前表示のフォントと配色 | パネルを開くたび。名前表示は起動時と設定の再読み込み時 |
| [rd.yaml](../../../rd.yaml) | RD サーバーのポート、統計、映像の既定値 | RD サーバー起動時 |

- Mod とグリッドは CLI → `AXIAL_MOD` / `AXIAL_GRID` → YAML → 既定値の順で優先します。画面取得の CLI 指定も YAML に優先します。
- Viewport の名前タブとカーソルの名前タグはパネルと同じ `font` を使います。枠・タブ・ほかの Seat の標準カーソルの配色は `accent` を基準にします。既定の設定ディレクトリで `wmc.yaml` を保存すると既存の Viewport にも反映されます。パレットだけを編集した場合は `kill -HUP <PID>` で Axial に再読み込みを指示してください。
- WMC は個別指定色 → `palette_file` → デスクトップの配色 → 既定色の順で選びます。パレットには `background`、`text`、`accent`、`selection` だけを指定します。パレットとシェーダーの相対パスはそれぞれ指定元の YAML が基準です。
- RD はクライアントで指定した映像設定だけを接続ごとに上書きします。認証情報と鍵は専用の `rd/` に保存します。

## コマンドの使い分け

| コマンド | 用途 |
|---|---|
| `axial [オプション] [-- アプリ 引数...]` | セッションを開始する。`--` 以降は起動するアプリへ渡す |
| `axial info` | バージョン、ライセンス、GitHub へのリンクを表示する |
| `axial settings` | 設定ファイルと接続中の画面配置を編集する |
| `axial wmc` | WMC の設定を表示・検証する。パネル自体はセッション内のショートカットで開く |
| `axial-rd-server [IP]` | サーバーを手動起動する。IP 省略時はループバックのみ |
| `axial-rd-server passwd USER` | RD アカウントの登録またはパスワード変更 |
| `axial-rd-client USER@HOST [オプション]` | [接続、一覧取得、映像診断](remote-desktop.md) |

各コマンドの `--help` に利用可能な引数が表示されます。`axial`、`axial wmc`、`axial-rd-server` では `--print-config` で既定の YAML を出力し、`--check-config` で設定を検証します。`--config FILE` はそのコマンドの設定ファイルだけを差し替えます。明示したファイルが存在しない場合はエラーです。検証時には画面、通信ポート、アカウントを開きません。

```bash
axial --check-config --config ./config.yaml
axial wmc --check-config --config ./wmc.yaml
axial-rd-server --check-config --config ./rd.yaml
```

## セッションの設定

```bash
dir="${XDG_CONFIG_HOME:-$HOME/.config}/axial"
mkdir -p "$dir"
cp -n /usr/share/doc/axial/examples/config.yaml "$dir/config.yaml"
axial --check-config
```

`config.yaml` の設定は、項目ごとに反映時期が異なります。保存した変更は全 Seat でキーとボタンを離すと反映されます。

| 分類 | 保存で反映 | Axial の再起動で反映 |
|---|---|---|
| [画面と配置](#複数の物理出力) | `initial_size`、`initial_position` | `gpu`、`outputs` の端子・モード・位置、`rotations`、`subpixel`、`grid` |
| [アプリとシェル](#シェルとアプリの起動) | `terminal` | `shell`、`shell_helpers`、`clipboard_helpers`、`xwayland` |
| [キーボード](#キーボードと日本語入力) | `keyboard`、`shortcuts`、`single_seat_apps` | `ime` |
| [物理入力の Seat](#物理入力の-seat) | `physical_seats`（追加には空き枠が必要） | `preallocated_seats` |
| [外観](#ウィンドウの外観) | `theme`、`accent`、`unfocused_border_color`、`window_corner_radius`、`shaders` | `decorations` |
| [描画の同期](#描画の同期) | `client_scheduling`、`frame_margin_us`、`client_sync`、既存出力の同期設定 | 出力の追加・削除や並べ替え |
| [アニメーション](#アニメーション) | `animation`、`thumbnail_fps` | — |
| [リモートアクセス](#リモートアクセス) | `mcp`、`rd_server`（起動時に `capture: true` が必要） | `capture` |

DMS などのデスクトップ通知と標準エラー出力で、反映した項目と再起動待ちの項目を確認できます。通知サービスに接続できなくても自動リロードは続きます。設定ファイルの検証や反映の準備に失敗すると、以前の設定を維持して理由を表示します。`wmc.yaml` のラベル設定だけが不正な場合は、以前のラベルを維持し、警告を表示します。

既定の設定ディレクトリがなければ起動時に作成し、初回の保存から検知します。`--config` で指定したファイルも監視します。ディレクトリを監視できない場合や、シンボリックリンクの参照先だけを更新した場合は、Axial 本体の PID に `kill -HUP <PID>` を送ると読み直せます。

ファイルがなくても既定値で動作します。`--print-config` で既定の設定例を表示し、`--check-config --config ./config.yaml` で任意のファイルを画面切り替えなしで検証できます。

<a id="single-seat-apps"></a>
### 一つの Seat しか扱えないアプリ

手元では操作できるのに RD や MCP から入力できない場合に使います。通常は自動判定するため、既定値は `[]` です。

1. [WMC](controls.md#wmc) の `info #1` などで対象を選び、**Copy path** で実行ファイルのパスをコピーします。
2. **Applications → Single-seat compatibility → Add** に貼り付け、**Apply** を押します。名前で検索して候補から選ぶこともできます。起動スクリプトを使う場合は、Wayland に接続する実行ファイルを指定します。
3. アプリを完全に終了して起動し直します。自動判定に戻すには該当行の **Remove** を選び、同様にアプリを再起動します。

設定ファイルには実行ファイルの絶対パスを並べます。

```yaml
single_seat_apps: [/opt/example/bin/editor]
```

指定したアプリの新しい接続には主 Seat（既定は `seat0`）だけが見えます。クリックや WMC で操作する Seat を切り替えられます。他の Seat の IME 入力欄やクリップボードを使う権限は与えません。

### セッションとシェル

**Session → Desktop shell** で[シェルの起動コマンド](#シェルとアプリの起動)を指定します。DMS がインストール済みなら候補から選べます。シェルの選択だけで補助アプリに権限が付くことはありません。

- **Trusted shell helpers** と **Clipboard access** には、信頼する実行ファイルだけを絶対パスで登録します。シェルを空欄に戻す前にシェル用の補助アプリを削除します。
- **X11 applications** で [XWayland の起動](#x11-アプリを使う)、**Application title bars** で[アプリ側の装飾](#タイトルバー)を切り替えます。いずれも次回のセッションから有効です。

### リモートアクセス

設定の [**Remote access**](../../assets/screenshots/remote.png) で [リモートデスクトップ](remote-desktop.md) と [Axial MCP](viewport.md#axial-mcp) を個別に切り替えられます。どちらも起動時に `capture: true`（既定）が必要です。

- **Remote desktop** は既定でオフ（`rd_server: null`）です。設定画面で初めてオンにすると、待受 IP は同じ PC 内からだけ接続できる `127.0.0.1` になります。別の端末から接続するには[ホストのアドレス](remote-desktop.md#ホストの設定)を指定します。オフ（`null`）にするか IP を変更すると、Axial が起動したサーバーへの接続が切れます。手動起動したサーバーには影響しません。
- **Axial MCP**（`mcp: true` が既定）をオフにすると、操作用 Seat を返却し、閲覧中の画面も閉じます。ほかのアプリの画面取得は続きます。

**Screen capture** の変更は Axial の再起動で反映します。画面取得を無効にするときは先に RD をオフにします。操作する RD・MCP 接続ごとに[予備 Seat](#予備-seat-の数) が 1 枠必要です。閲覧だけなら 0 枠でも使えます。

**Axial MCP** の **Pointer move** は移動時間（0〜1000 ms、既定 0 で即時）、**Idle timeout** は未操作時に接続を解放するまでの秒数（1 以上、既定 300）です。`config.yaml` の `mcp_defaults.cursor_duration_ms` と `mcp_defaults.idle_timeout_secs` に保存し、`axial-mcp` の次回起動時に読みます。ホストの[起動引数](viewport.md#mcp-の起動設定)が優先されます。操作や閲覧を許可する範囲はホスト側で指定します。

### ウィンドウの起動サイズ

`config.yaml` の `initial_size` に幅、高さの順で指定します。既定では起動先の画面の半分の幅と、画面の高さ全体で開きます。

```yaml
initial_size: [50vw, 100vh]
```

[WMC の `resize`](../wmc.md) と同じ単位を組み合わせられます。整数はグリッドのマス数、`px` は論理ピクセル、`vw` と `vh` は画面の幅と高さに対する割合です。`full` はその軸いっぱいに広げます。例えば `[8, full]` は幅 8 マスで高さ全体、`[960px, 75vh]` は幅 960 ピクセルで高さ 75% です。

保存後に開くウィンドウから適用します。WMC と同じく画面全体を基準にグリッドへ丸め、アプリのサイズ制限に合わせます。パネルの高さを引かないため、常時表示のパネルがウィンドウに重なることがあります。ポップアップと固定サイズのウィンドウには適用しません。

### 起動と復元の位置

設定画面の **Viewport → Placement** または `config.yaml` の `initial_position` で変更します。新規ウィンドウと **Mod + Tab**・WMC の `restore` で呼び戻すウィンドウに適用します。復元時はサイズを維持します。

| 値 | 配置 |
|---|---|
| `center` | 画面中央に重ねる |
| `cascade`（既定） | 中央から右下に 1 マスずつずらす。端に達した軸は止め、両軸が端に達したら中央から繰り返す |
| `avoid` | 左上から行ごとに空きを探す。空きがなければ `cascade` を使う |

`initial_size: [50vw, 100vh]` と `initial_position: avoid` を組み合わせると、偶数列の空の画面で最初の 2 枚が左右に並びます。親のあるダイアログは中央に表示します。

### タイトルバー

既定の `decorations: none` では、装飾の切り替えに対応したアプリのタイトルバーを隠します。アプリ側のタイトルバーを使うには、`config.yaml` のトップレベルに `decorations: client` と書き、Axial を再起動します。アプリが画面の一部として描くタブやヘッダーは残ります。

### X11 アプリを使う

標準インストールでは `xorg-xwayland` が入り、新規の `config.yaml` で次の設定が有効になります。後から追加する場合は `sudo pacman -S --needed xorg-xwayland` を実行し、既存の `config.yaml` の最上位で有効にしてから Axial に再ログインします。

```yaml
xwayland: true
```

有効にするとセッション開始時に Axial が Xwayland を起動し、アプリに `DISPLAY` を渡します。サービスを別途起動する必要はありません。Axial 内の端末で `echo "$DISPLAY"` を実行すると接続先を確認できます。`xdpyinfo` があれば接続も試せます。`false` または設定の省略で無効になります。

この試作版では X11 アプリが固定画面一枚と一つの操作用 Seat を共有します。ソースから直接ビルドするときは[画像の貼り付けに対応したビルド手順](../xwayland.md#クリップボードと主選択)を使ってください。

## ショートカット

**Shortcuts** と **Applications** では **Record** を押し、使いたいキーを一緒に押します。押したキーと残り時間が表示され、最初のキーを離すと記録が終わります。修飾キーだけの項目では、そのキーだけを押して離します。**Esc** 単独、別の場所のクリック、フォーカス移動、10 秒の経過で中止します。記録対象は設定画面を操作した Seat の一組だけです。文字で入力するには鉛筆アイコンを押します。

**Shortcuts** のウィンドウや Viewport の操作は、記録を終えるか、手入力を確定すると保存されます。競合する場合はその行に理由が表示され、元の設定が残ります。アプリのグローバルショートカットは下記の許可画面または **Edit** で確定します。

変更する項目だけを書けます。例えば、端末を開くキーを **Mod + Shift + Enter**、方向キーを **J / L / I / K** に変更できます。

```yaml
terminal: [konsole, --separate]
shortcuts:
  terminal: Mod+Shift+Enter
  resize_full: Mod+F
  minimize: Mod+H
  restore: Mod+Tab
  zoom_in: Mod+PageUp
  zoom_out: Mod+PageDown
  close: Mod+Q
  force_close: Mod+Q
  left: J
  right: L
  up: I
  down: K
```

`zoom_in` と `zoom_out` には Mod を含めます。1 回でホイール 1 目盛り分のズームになり、Mod を離すと等倍に戻ります。

[矢印キーの早見表](controls.md#矢印キーの早見表)の 8 通りはそれぞれ独立しています。例えば `pan` を変えても `pan_boundary` は変わりません。`pan`、`carry`、`resize` はマウス移動にも使います。マウスで運びながら広げる操作は `carry_resize`、矢印でのフォーカス移動は `focus` で別々に設定できます。

方向キーに組み合わせる修飾キーは[操作ごとに指定](../wm.md#方向キーの操作)します。例えば次の設定では、**Mod + Shift + 矢印** で領域を交換し、**Mod + Ctrl + Shift + 矢印** で境界まで移動します。通常の移動やマウス操作は変わりません。

```yaml
shortcuts:
  pan_boundary: Mod+Ctrl+Shift
  swap: Mod+Shift
```

Mod に Home を使う場合、`Home+Enter` と `Mod+Enter` は同じキーです。どちらかを変更するか、`shortcuts.commands: {}` で既定の Alacritty 割り当てを外してください。

`terminal` は実行ファイルと引数の配列です。シェルは介しません。`shortcuts` では物理キー名を使い、英字の大文字・小文字は区別しません。大文字の入力には `Shift` を明示します。`close` と `force_close` の組み合わせを除き、同じ操作条件に対する二重割り当てはエラーになります。たとえば方向キーに `H` を使うなら、最小化の `Mod+H` も変更してください。

`close` は押した時点で終了を要求します。`force_close` は長押し専用です。両方を同じキーにすると、終了を要求したまま押し続けて強制終了できます。`force_close: Mod+Shift+Q` のように別のキーにすると、そのキーを短く押しても終了を要求しません。どちらの設定でも警告後にさらに 5 秒間の長押しが必要です。

音量キーと音量キーを送るローラーは、WirePlumber の `wpctl` で既定の出力を 5% 刻みで調整します（上限 100%）。ミュートは出力とマイクに対応します。再生操作は Axial と同じ D-Bus セッションの MPRIS プレーヤーに届きます。再生中、次に一時停止中のプレーヤーを優先します。専用バスで起動した場合は、再生アプリも Axial 内で起動してください。

`shortcuts.commands` を指定すると既定のコマンド一覧を置き換えます。**Mod + Enter** で Alacritty を起動するには次の行を残してください。Linux の `KEY_*` 名（接頭辞は省略可）、マウスの `BTN_*` 名、修飾キーとの組み合わせを使えます。配列はコマンドと引数、文字列は組み込み操作です。`null` でそのメディアキーの既定動作を解除できます。

```yaml
shortcuts:
  commands:
    Mod+Enter: [alacritty]
    F13: play_pause
    BTN_SIDE: previous
    Mod+BTN_EXTRA: next
    Mod+E: [dolphin]
    BrightnessUp: [brightnessctl, set, "+5%"]
    MicMute: null
```

組み込み操作は `volume_up`、`volume_down`、`mute`、`mic_mute`、`play_pause`、`play`、`pause`、`stop`、`previous`、`next` です。独自 HID レポートや `REL_DIAL` のみを送るデバイスは対象外です。

### アプリのグローバルショートカット

`xdg-desktop-portal` を導入し、`./run.sh` または `axial-session` で起動します。Axial 内から [GlobalShortcuts](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html) 対応アプリを起動し、アプリ側で登録を要求します。アプリにはポータルが識別できるアプリ ID が必要です。`AXIAL_PORTAL=0` では利用できません。

1. アプリ ID と操作を確認し、提案されたキーを使うか、**Record** または鉛筆アイコンで変更します。通常キー一つに修飾キーを組み合わせられます。
2. **Allow on** で操作ごとに Seat を選びます。選択した Seat だけで有効になります。**Virtual** は仮想 Seat、**Offline** は現在接続されていない保存済みの Seat です。RD は接続ごとに新しい名前を使います。MCP は同じ入力名で再接続すると許可を再利用します。
3. 同じ Seat の別の操作や Axial のキーと競合すると、該当行に理由が表示されます。キーを変更するか、競合した Seat を外します。Seat が重ならなければ同じキーを別の操作に割り当てられます。
4. 画面下の件数を確認し、**Allow selected** で選択した操作を許可します。初回に全件を断るには **Deny all** を押します。既存の許可からすべての Seat を外すと取り消し件数が表示され、**Save changes** または **Revoke all** で確定します。**Cancel** は既存の許可を変更しません。

キーとボタンがすべて離れて設定が反映されると、別のウィンドウにフォーカスがあってもアプリに通知が届きます。画面ロック中や、フォーカス先がショートカットを抑止している間は発火しません。

**Shortcuts → Global shortcuts** にはアプリ別に許可したキーと Seat が並びます。変更は **Edit → Save**、取り消しは **Edit → Revoke → Revoke shortcut** で確定します。**Back** で編集中の状態に戻れます。アプリの終了後も変更できます。保存先は `shortcuts.global` です。例えば次の設定では `seat0` と MCP の `writer` が同じ操作を使えます。

```yaml
shortcuts:
  global:
    - app: org.example.Keys
      id: talk
      description: Push to talk
      trigger: Ctrl+Shift+F8
      seats: [seat0, "virtual:writer"]
```

## ウィンドウの外観

### ウィンドウの角丸

**Appearance → Corner radius** で角の半径を変更できます。既定は 10 px です。数値欄には 0〜255 の整数を入力できます。0 で角丸を無効にできます。

```yaml
window_corner_radius: 10
```

画面の角に接したところは直角のままです。例えば左半分いっぱいに配置すると、右上と右下だけが丸くなります。グリッドの端に残るわずかな余白は無視します。全画面では四隅とも直角です。

移動やリサイズで画面の角に接したり離れたりすると、該当する角だけが滑らかに変化します。速さと動き方はほかの操作と同じ `animation.duration_ms` と `animation.easing` に従います。時間を 0 にすると即座に切り替わります。

### 非フォーカス枠

**Appearance → Unfocused border** でフォーカスのないウィンドウの枠色を選べます。**Desktop** ではこの色の編集欄が直接開きます。**Hide border** で非表示にし、**Show border** で既定色に戻せます。

`config.yaml` では sRGB の各成分を 0〜1 で指定します。既定は次の青みがかったグレーです。`null` を指定すると非フォーカス枠だけが消えます。

```yaml
unfocused_border_color: [0.32, 0.35, 0.40]
```

## 描画の同期

**Settings → Graphics → Scheduling** で、アプリに次の画像を要求する時刻と、見積もりに加える余裕を変更できます。方式や数値を選んだ段階では図と編集内容だけが変わります。**Apply** で[試用を開始](#変更が反映されるタイミング)し、**Keep changes** でまとめて `config.yaml` に保存します。試用中にファイルが再読み込みされると試用を中止します。別の設定ファイルを開いている場合は **Save file** でそのファイルだけを更新します。

**Spread・Batch・Hybrid は比較実験用のため、3 方式とも削除予定です。** 継続して使う設定には既定の Immediate を選んでください。

| Frame callback timing | 通知のタイミング |
|---|---|
| Immediate（既定） | 通知できるようになったらすぐ送ります。 |
| Spread | 優先度の高い順に、合成の直前から逆算して描画時間を確保します。 |
| Batch | 最も時間のかかるアプリに合わせて一斉に送ります。 |
| Hybrid | 最上位の時間を確保し、次の順位から順に間隔を半分にします。 |

<img src="../../assets/screenshots/scheduling.png" width="720" alt="Hybrid の例。優先度の高いアプリは画像選択の直前に配置し、下位ほど通知間隔を狭める">

方式を選ぶと図が切り替わります。時間は左から右へ進み、上の行ほど優先度が高くなります。各行の短い縦線が通知、太い棒が応答時間の見積もり、末尾の細い棒が固定余裕です。右端の縦線は Axial が合成に使う画像を選ぶ時刻です。図は応答時間が等しい 4 アプリの例で、実際の GPU の動作や計測値は表示しません。

**Frame margin (µs)** は各見積もりに加える固定の余裕です。例えば 100 を指定すると、合成の準備、提出後の処理、アプリの応答にそれぞれ 100 µs を加えます。

- **Displays** で端子ごとの同期、周期と優先度を変更できます。周期を空欄にすると画面の Hz に従います。現在のセッションが `config.yaml` から選んだ端子だけが試用対象です。新たに追加した端子など、再起動の表示がある行は保存だけ行います。自動検出中は **GPU and startup → Customize** で端子を指定し、その設定で Axial を起動してください。
- **Applications → Add app** で Wayland のアプリ ID または X11 クラス名を入力します。**Edit** から変更・削除できます。周期を空欄にするとアプリ独自の制限を外します。
- Spread と Hybrid ではキーボードフォーカスのあるウィンドウを優先します。**Mod + /** で `priority #12 2` や `priority viewport 1` を実行すると、対象を閉じるまで[優先度を上書き](controls.md#描画の優先度を変える)できます。`auto` で解除できます。

```yaml
outputs:
  - {connector: card1-DP-1, hz: 165, sync_priority: 1}
  - {connector: card1-HDMI-A-1, hz: 60, sync_period_us: 33333}
client_scheduling: immediate
frame_margin_us: 100
client_sync:
  org.example.Player: {sync_period_us: 33333}
  org.example.Viewer: {sync: false}
```

- `outputs` の各端子は `sync: true`、`sync_priority: 0` が既定です。大きい値ほど先に[提出目標](../frames.md#提出時刻の決め方)に合わせて時間を確保します。`sync_period_us` を省くと画面の周期を使い、画面より短い指定は画面の周期に合わせます。`sync: false` の出力は周期を予約せず、更新要求に応じて空き時間に描きます。
- `frame_margin_us` は準備と提出後の見積もりにそれぞれ加える固定の余裕です。既定は 100 µs です。余裕と周期には正の整数を指定します。
- `client_sync` は Wayland のアプリ ID または X11 のクラス名と完全一致で照合します。`sync_period_us` は同期中の同じ Surface への通知の最短間隔です。`sync: false` では画面の周期に合わせず、通知だけを繰り返し要求しても自動では進みません。サムネイルの制限は共通です。
- 設定ファイルで選択した物理出力は、同じ端子の同期設定を保存時に反映します。自動検出、コマンドラインで画面を指定した場合、ヘッドレス出力には出力ごとの既定値を使います。

## アニメーション

移動・ズーム・リサイズ・ウィンドウの表示・終了・最小化と枠の色の切り替えに共通の曲線を使います。標準の枠は太さを変えず、フォーカスが移ると非フォーカス色とアクセント色の間を滑らかに変化します。設定を変更すると、進行中のアニメーションは目標位置で完了し、次の操作から新しい設定を使います。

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

### ズームアウト中の更新頻度

`thumbnail_fps: 5` を指定すると、ズームアウトで等倍枠の外にだけ見える Window のフレーム通知を Surface ごとに毎秒最大 5 回に抑えます。いずれかの等倍枠に一部でも入ると通常頻度に戻ります。`0` は通知を保留し、既定の `null` は制限しません。合成速度やアプリ自身による描画は制限しません。

## Shell の配色に合わせる

`config.yaml` で `theme: relative` を指定すると、[XDG Settings ポータル](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html) が公開する明暗・アクセント色・高コントラストの設定に追従します。Shell 専用のプラグインは不要です。連動を解除するには既定の `theme: fixed` に戻します。

Axial は明暗とコントラストから背景色と文字色を選び、背景を壁紙の下に描きます。アクセント色はフォーカス枠、Mod 中のグリッド、Viewport 枠に使い、カスタムシェーダーにも標準色として渡します。開いている設定画面、Info、WMC にも変更が反映されます。WMC では `wmc.yaml` の個別指定が優先されます。

Shell 独自の配色は完全には再現されません。アクセント色が未指定なら明暗に応じた既定色を使います。ポータルから設定を取得できなければ現在の配色を維持します。

**Fixed** で色を選ぶと、設定画面の選択項目やスライダーにもすぐに反映されます。設定画面と WMC では、見分けにくい背景色とアクセント色だけ明るさを自動調整します。保存する色、色見本、プレビューの枠色は変わりません。

**Desktop** の配色がまだ届いていないときは、設定画面とプレビューに既定色を使います。ズームやグリッドの濃さはそのまま調整できます。

**アプリの配色** は `theme: fixed` でもデスクトップの設定に追従できます。Axial から起動する Qt アプリでは、`QT_QPA_PLATFORMTHEME` が未設定の場合に `xdgdesktopportal` を使います。Xwayland では GTK のテーマ名を XSettings で通知し、対応する明暗のテーマがあれば切り替えます。

アプリ独自の指定が優先されることがあります。切り替えても背景色が変わらない場合は、アプリを再起動して確認してください。

## 枠とグリッドのシェーダー

**Graphics → Shaders** で `Built-in` と表示されている欄は標準の描画を使います。パスを消して Enter を押すと標準に戻ります。

反映を確認するには、**Window border** に [duotone.slang](../../../examples/shaders/duotone.slang) を指定して別のウィンドウにフォーカスしてください。フォーカス中は青から紫に変わる太い枠が残ります。`viewport_border` はズームアウト中の自分の等倍枠と、他の Viewport の枠の両方に適用されます。

ほかに [フォーカス時に光が一度流れる例](../../../examples/shaders/sweep.slang) と [外側を少し紫にする例](../../../examples/shaders/focus.slang) があります。[Viewport の四隅](../../../examples/shaders/viewport.slang) と [点のグリッド](../../../examples/shaders/grid.slang) も個別に試せます。

Arch パッケージでは `/usr/share/doc/axial/examples/shaders/` 内のファイルを絶対パスで指定できます。編集する場合はリポジトリのルートで次のようにコピーし、使いたいパスを **Graphics → Shaders** または `config.yaml` に指定してください。

```bash
dir="${XDG_CONFIG_HOME:-$HOME/.config}/axial/shaders"
mkdir -p "$dir"
cp examples/shaders/*.slang "$dir/"
```

```yaml
shaders:
  window_border: shaders/duotone.slang
  viewport_border: shaders/viewport.slang
  grid: shaders/grid.slang
```

パスは設定ファイルのあるディレクトリが基準です。省略または `null` で標準の描画を使います。カスタムシェーダーには `slangc` が必要です。信頼できるファイルだけを指定し、`axial --check-config` でコンパイルとインターフェイスを確認してください。Slang ファイルだけを編集したときも、`config.yaml` を再保存するか Axial に SIGHUP を送ると反映されます。

ウィンドウの枠はフォーカスの有無にかかわらず一つの関数で描きます。各ファイルに `decorate` を定義してください。例えば次の枠は、フォーカスに合わせて内側の 1 px が濃くなります。

```slang
float4 decorate(Decoration d) {
    float edge = d.edgeDistance();
    if (edge >= 2.0) return 0.0;
    return d.color * (edge < 1.0 ? 1.0 : lerp(0.4, 1.0, d.amount));
}
```

| 入力 | 意味 |
| --- | --- |
| `pixel`, `size`, `uv` | 矩形左上からの位置と寸法（画面 px）、矩形内の相対位置（0〜1）。`edgeDistance()` は角丸を含む輪郭までの内側の距離（px） |
| `radius` | 描画中の位置に最も近い角の現在の半径（0.25 px 刻み）。直角では 0。輪郭の外は Axial が自動で切り取ります |
| `origin`, `viewportSize` | Viewport 内の矩形左上と Viewport 全体の寸法（出力回転前の画面 px） |
| `baseColor`, `activeColor`, `color` | 非フォーカス色、フォーカス色、現在の補間色。Viewport 枠とグリッドは透明から設定色へ変化 |
| `active` | フォーカスを得る側、または Mod のガイドを表示する側で真 |
| `progress` | フォーカス切り替え、またはガイドのカメラ操作の経過時間。方向を問わず 0 → 1 |
| `amount` | イージング適用後のフォーカスまたはガイドの強さ（0〜1）。途中で反転しても現在値から続く |
| `motionProgress` | ウィンドウの表示・移動・リサイズの経過時間（0 → 1）。枠のフォーカスとは独立 |
| `phase`, `pitch` | グリッドの位置補正と間隔（画面 px）。グリッド上の座標は `pixel + phase` |

経過時間は `animation.duration_ms` を基準にします。動作が終わったときや継続時間が 0 のときは 1 です。色は入力・出力ともにリニア RGB の乗算済みアルファです。枠の関数には内側を含む矩形全体が渡るので、内容を透かす部分では `0.0` を返します。

## 物理入力の Seat

**Settings → Input seats** で、キーボードとマウスの割り当てを同じ一覧から変更できます。各 Seat は自分のカーソルとキーボードフォーカスを持ちます。

### キーボード 1 台とマウス 2 台を使う

1. **Add seat** を押し、追加した Seat の名前を `Guest` に変えます。先頭の `seat0` が主 Seat です。
2. **Device assignments** で、マウスはそれぞれ別の Seat だけを選び、共有するキーボードは両方を選びます。未指定の機器は主 Seat が受け取ります。
3. `Guest` のマウスで入力欄をクリックして文字を入力します。`seat0` のマウスで別の入力欄をクリックすると、同じキーボードでそちらに入力できます。

<img src="../../assets/screenshots/seats.png" width="720" alt="2 台のマウスを seat0 と Guest に分け、G913 KEYBOARD を両方に割り当てた例">

共有機器の入力は、割り当て先のうち最後にキーかボタンを押した **1 つの Seat** だけに届きます。ポインター移動やスクロールでは切り替わりません。キーの同時押しやドラッグは、その操作を始めた Seat で完了します。

共有キーボードで **Mod + F6** を押して離すと、設定順に次の Seat へ切り替わります。切り替え先で最後にフォーカスしたウィンドウに入力できます。キーは **Shortcuts → Next seat** で変更できます。[フォーカスの詳しい規則](../wayland.md#共有デバイスとキーボードフォーカス)

**Refresh** で接続した機器を再検出します。libinput が同じ機器と識別した端子は 1 行にまとまります。**Show all & paths** で機器のパスや電源ボタンなどを確認できます。

### 予備 Seat の数

**Spare seats** は次回起動時に追加で確保する枠数です。既定は **16 枠** で、物理 Seat を 2 つ設定して起動すると、合わせて 18 個の Seat がアプリに公開されます。起動後に追加する物理 Seat と操作用の RD・MCP 接続で予備枠を共有します。

- **再起動なしで反映**　機器の割り当て、Seat の追加・削除・改名は自動保存され、すべてのキーとボタンを離し、ジェスチャーが終わると反映されます。空きが足りない場合は現在の割り当てと接続を維持し、再起動が必要なことを通知します。
- **再起動で反映**　予備枠数とアプリに公開する `wl_seat.name` の変更です。更新前の `config.yaml` に `preallocated_seats: 1` が残っている場合は、**Spare seats** で **16** を選び、Axial を再起動してください。

### 設定ファイルで割り当てる

同じ機器を共有するには、各 Seat の `devices` に同じパスを書きます。次の例では 1 台目のマウスは未指定なので `seat0` が受け取ります。パスは環境に合わせてください。

```yaml
physical_seats:
  - name: seat0
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
  - name: Guest
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:3:1.0-event-mouse
shortcuts:
  next_seat: Mod+F6
```

名前には半角英数字・`-`・`_` を 1〜32 文字使えます。重複はできません。`seat0` は先頭の主 Seat 専用、`reserved-` で始まる名前は予約済みです。

設定画面で選ぶと、接続ポートを示す `by-path` を優先し、なければ `by-id` を保存します。`by-path` の場合は同じポートへ接続してください。未接続でも保存した割り当ては残ります。安定したパスがない機器は主 Seat で使えます。

## キーボードと日本語入力

**Keyboard** で **Choose** を押すと、この環境の XKB に登録された候補を選べます。名前やコード（`Japanese`、`jp106` など）を入力し、**↑ / ↓** と **Enter** またはクリックで選びます。コードの直接入力もできます。

- **Layout** は配列、**Model** は物理キーボードです。**Variant** にはその配列用の候補が並びます。配列を変更すると、変更した位置のバリアントが標準に戻ります。
- 複数の配列は **Layout** に `us,jp` のように入力し、**Choose** で編集する位置を選びます。対応する **Variant** の例は `,kana`（英語は標準、日本語はかな）です。
- **Options** は選択するたびに有効・無効を切り替えます。排他的なグループでは新しい選択が優先されます。**Done** で一覧を閉じます。

- 日本語配列は `keyboard.layout: jp` と `model: jp106`、英語配列の例は `us` と `pc105` です。既定のリピートは長押し600ミリ秒後から毎秒25回です。`repeat_rate: 0` で無効にできます。
- 既定の `ime: fcitx5` では、`gdbus` でセッションバス上の Fcitx5 に Seat ごとの Wayland 接続を渡します。Fcitx5 が未起動なら D-Bus が起動します。TTY にセッションバスがない場合は起動コマンドの先頭に `dbus-run-session --` を付けてください。
- **Keyboard → Input method** に **Fcitx5 (not found)** と表示されたら、`fcitx5` が設定画面の `PATH` に見つかりません。Fcitx5 を使う場合はインストール先を確認し、**Keyboard** を開き直してください。
- Fcitx5 に Mozc を追加します。Wayland の文字入力を優先するため、Axial は `GTK_IM_MODULE` を空にし、`QT_IM_MODULES=wayland;fcitx` を設定します。従来の Qt 向けには `QT_IM_MODULE=fcitx` を残します。`ime: ibus` は両方に `ibus` を設定し、`ime: inherit` は起動元の環境を引き継ぎます。
- 手元・RD・MCP で入力モードを分けるには、Fcitx5 の **グローバルオプション → 動作 → 入力状態を共有する** を **いいえ**（`ShareInputState=No`）にします。Axial の **Keyboard → Text input** で **Fcitx5** を選ぶとこの手順が表示されます。Axial は Fcitx5 の設定を変更しません。
- [Seat ごとの変換](../wayland.md#ime-seat)には、操作する Seat でアプリが `text-input-v3` を有効にする必要があります。Konsole などの Qt アプリで主 Seat からしか日本語を入力できない場合は、対象を [Applications → Single-seat compatibility](#single-seat-apps) に追加し、アプリを再起動してください。
- 切り替えが連動して見えるときは、別プロセスの端末を二つ開き、片方だけで半角／全角を押して両方で `A` と Enter を押します。トレイや `fcitx5-remote -n` の表示だけでは、各 Seat が「あ」「a」のどちらを入力するか分かりません。MCP では `key` で確認します。`text` は IME を経由しません。
- XIM や GTK・Qt の `fcitx` モジュールでは、アプリと Fcitx5 が入力状態を管理します。同じ入力欄を RD と MCP で使う場合、`ShareInputState=No` でも入力モードを共有することがあります。
- 端末で `a` を短く押して1文字だけ入ることを確認します。続いて Fcitx5 の切り替えキー（例として半角／全角や Ctrl + Space）を押し、`nihon` → Space → Enter で「日本」を確定します。

## シェルとアプリの起動

### Dux Modular Shell（DMS）の設定例

[インストール](../guide.md)中に **1** を選ぶか、`bash ./install.sh --dms` を実行します。既存の設定を残して手動で [DMS](https://duxlabs.dev/docs/dms/installation/) を追加する場合は、Arch Linux / CachyOS で `sudo pacman -S dux-shell grim` を実行します。

手動の場合は[設定例をダウンロード](../../../examples/dms.yaml)して `~/.config/axial/config.yaml` に統合します。既存の `shortcuts` と `commands` には項目を追記し、同名のキーを重複させないでください。DMS の systemd 自動起動を併用せず、設定後に再ログインします。

```yaml
shell: [dms, run]
shell_helpers: [/usr/bin/dms]
clipboard_helpers: [/usr/bin/dms]
theme: relative

shortcuts:
  screenshot_editor: []  # Print Screen saves a PNG directly with grim.
  commands:
    Mod+Enter: [alacritty]
    Mod+Space: [dms, ipc, call, launcher, toggle]
    Mod+V: [dms, ipc, call, clipboard, toggle]
```

**Mod + Space** でランチャーを開閉します。端末からは [`dms ipc call launcher toggle`](https://duxlabs.dev/docs/dms/keybinds-ipc#launcher) を実行できます。

**Mod + V** で DMS の履歴を開き、項目を選んで貼り付け先で **Ctrl + V** を押します。履歴の収集・保存は DMS が担当します。

Island 横の空白から背後のウィンドウを操作するには、[空白部分のスクロールをオフ](workarounds.md#dms-island)にします。

<a id="dms-notifications"></a>
**通知の本文を読む**　Island の小さい表示では件名しか読めないことがあります。DMS のバー設定の「Notifications」で **Expand by default** をオンにすると、届いた通知を広げて表示します。通常のポップアップを使う場合は **Use standard popups** をオンにします。Axial の強制終了警告は Critical ですが、表示サイズは DMS 側で決まります。

**PrintScreen** を押すと grim が操作中の Viewport を撮影し、PNG を直接保存します。[端末からの撮影と出力指定](sharing.md#スクリーンショット)も参照してください。

`theme: relative` で XDG Settings ポータルが公開する配色に追従します。

`clipboard_helpers`（既定 `[]`）には信頼できる実行ファイルだけを絶対パスで指定します。登録したプログラムは単独起動時もクリップボードと主選択の読み書きができます。DMS は[主選択の Offer を解放しない問題](../wayland.md#dms-のクリップボード履歴)があるため、通常のコピーを履歴に取り込み、文字選択だけの変更は取り込みません。履歴ツールで `wl-paste --watch` や `wl-copy` を使う場合は必要なものだけ追加します。変更後は再ログインしてください。

`shell` は実行ファイルと引数の配列です。既定の `[]` ではシェルを起動しません。シェルが終了しても Axial は動作を続けます。

Axial の標準カーソルは内蔵の AOSP 形状です。手元ではテーマにかかわらず白縁の黒で表示し、ほかの Viewport には操作元の枠と同じ色で映ります。大きさは起動時の環境変数 `XCURSOR_SIZE`（既定 24、1〜128 px）で指定します。待機中は静止画です。アプリがカーソル画像を指定する場合は、その画像を表示します。

DMS 2.2 は UI を `dms qs` として起動します。以前の設定に `shell_helpers: [/usr/bin/qs]` が残っていれば、上の例のように `/usr/bin/dms` に変更してください。

`shell_helpers` には、Shell が直接起動する信頼済みの実行ファイルを絶対パスで指定します。既定の `[]` では Shell 本体だけに管理権限を与えます。変更は Axial の再起動で反映します。

登録した子プロセスも、ウィンドウの選択・最小化・最大化・終了、クリップボードと主選択の読み書き、ロックキー状態の取得ができます。汎用のコマンド実行環境を登録すると、その環境で実行するコードにも権限が及びます。起動スクリプトを使う場合は `exec` で Shell に置き換えてください。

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

## 複数の物理出力

**Settings → Graphics → Arrange displays** で接続中の実画面を並べます。

1. 画面を選び、時計回りの回転角を指定します。ドラッグすると隣の画面の辺に吸着します。**Row** で横一列、**Column** で縦一列に並びます。
2. 微調整には各画面の左上の **X**・**Y** をピクセルで入力します。右と下が正方向です。画面が重なる場合や、辺を通って全画面を行き来できない場合は適用できません。
3. **Apply** で配置と回転を試します。表示とポインタの移動を確認し、15 秒以内に **Keep changes** を押すと配置を保存します。表示に問題があればそのまま待つと元に戻ります。画面の抜き差しや他のツールで配置が変わった場合は **Refresh** で読み直します。

**Graphics → GPU and startup** で描画 GPU を選びます。通常は **Automatic** のままで、指定端子と画面の接続先に合わせて GPU 間転送の少ない経路を優先します。[自動選択の優先順位](../outputs.md#選択の優先順位)も参照してください。

GPU を固定するには名前と接続端子を確認してその行を選びます。設定は自動保存され、次回の Axial 起動時に反映されます。**Refresh** で一覧を更新できます。指定した GPU が見つからないときは、再起動前に **Automatic** に戻すと `gpu` の指定を解除できます。

端末では `axial --list-gpus` で描画候補、接続中の端子、自動選択時のモード、推奨解像度で選べる Hz を確認します。手動設定には DRM ノードの絶対パスを使います。設定画面では、利用できれば番号の変化に強い `/dev/dri/by-path/` を使います。出力端子は `--output` で独立して選べます。

```yaml
gpu: /dev/dri/by-path/pci-0000:00:02.0-render
```

`--gpu /dev/dri/renderD128` のような起動引数は設定より優先されます。指定先が使えない場合は起動を中止します。Vulkan 非対応のカードへの出力は、[DMA-BUF を共有できる組み合わせ](../outputs.md#描画-gpu-と出力カード)で試せます。複数のカードにまたがる同時表示は実験段階で、実機未確認です。

**GPU and startup → Physical displays** の **Automatic** は接続中の画面を自動検出します。外部モニターを外して使うことがある場合は、この設定がおすすめです。

**Customize** で使用する画面を固定できます。**Add** と **Remove** で対象を選び、**Make primary** で主画面を変更します。各画面で **Auto** または推奨解像度で使える Hz を選びます。**World origin** はその画面が見る範囲の左下の座標です。物理配置と回転は DMS などで変更できます。

変更は自動保存され、次回起動時に反映されます。**固定した画面が未接続か、指定した Hz が使えない場合は起動できません。** 自動検出に戻すには **Use automatic** を選ぶか、`config.yaml` で `outputs: []` とします。

```yaml
outputs:
  - {connector: card1-eDP-1, hz: 60}
  - {connector: card2-DP-1, hz: 120, origin: [1920, 0]}
```

先頭が主画面です。`hz` を省くと **Auto**、`origin` を省くと主画面は `[0, 0]`、追加画面は右端に並びます。`origin` は負の座標も使えます。

起動時に `--output`、`--secondary`、`--hz` のどれかを指定すると、その回は `outputs` 全体を無視します。`--headless` でも物理画面の指定は使いません。`--output` だけなら対象の1台を最高解像度・最高 Hz で起動します。`--hz` は希望の Hz を推奨解像度で探します。端子名が複数のカードで重複する場合は、次のように `axial --list-gpus` で確認したカード名を付けて区別してください。端子名が一意なら `DP-1` のように省略できます。

```bash
axial --output card1-DP-1 --hz 60 --secondary card2-DP-1 30 3840 0 --duration 120
```

`--secondary 端子名 Hz X Y` は繰り返し指定できます。X、Y は追加画面の左下を示す World 座標です。右と上が正で、負の座標も使えます。中央のグリッド領域が最寄りの交点に揃います。主画面と同じ領域を見る場合は `0 0` を指定します。各画面は独立した表示周期とバッファを使います。

未設定の画面は主画面から右へ並びます。DMS、wdisplays、wlr-randr など、Wayland の出力管理に対応したツールで実画面の位置と回転を変更できます。たとえば、4K の 2 枚目を縦置きにして主画面の左に並べるには、出力名と回転方向を実機に合わせて次のように指定します。

```sh
wlr-randr
wlr-randr --output DP-6-Viewport --transform 270 --pos -2160,0
```

左と上は負の座標です。倍率は 1、解像度とリフレッシュレートは現在の値のまま、各画面を有効にして適用してください。未対応の設定を含む場合は変更全体が拒否されます。回転した画面を共有していた場合は選び直してください。

位置と回転は出力名ごとに `$XDG_STATE_HOME/axial/outputs.json`（通常は `~/.local/state/axial/outputs.json`）に保存され、再起動や再接続後も復元されます。初期配置に戻すには Axial の終了後にこのファイルを削除します。画面の並べ替えで World 上のカメラは移動しません。

各物理 Seat のポインタを上下左右の接している辺から移すと移動先のカメラを Mod で操作できます。操作中と Grab 中は移動しません。パネルとそのポップアップは Shell が指定した出力に表示します。出力を省略した場合は主画面に表示します。画面共有は出力ごとに選べます。端子を外すと Viewport を保持したまま wl_output を解除し、パネルとその出力の画面共有を閉じます。再接続したら、共有先を選び直してください。

自動検出時は、起動時に開いたどのカードでも、空き端子につないだ画面を右端に追加します。明示指定時は指定した端子だけを使用します。再接続時は起動時と同じ条件で表示モードを選び直します。明示した Hz に対応しない端子は停止したままになります。仮想画面のサイズは起動時のままです。詳細は[物理出力の仕様](../outputs.md)を参照してください。

配置が保存されていない画面の初期回転は **GPU and startup → Initial rotation** または YAML の `rotations: {DP-2: 270}` で指定できます。端子名は実機に合わせ、描画を時計回りに回す角度を 0、90、180、270 から選びます。未指定は 0 度です。90 度と 270 度では 3840×2160 の画面を 2160×3840 として配置・共有します。

**GPU and startup → Subpixel layout** では、Wayland アプリに伝える画面ごとのサブピクセル配列を選べます。**Auto** は DRM の報告値を使い、不明なら `Unknown` を伝えます。報告値は `axial --list-gpus` で確認できます。

配列が分かっている画面だけ、たとえば `subpixel: {DP-2: rgb}` と指定します。横配列は `rgb`・`bgr`、縦配列は `vrgb`・`vbgr`、配列がない画面は `none` です。回転は別に通知するため、縦置きでも回転前の配列を指定します。変更は次回起動時に反映され、文字の描画方法はアプリが決めます。
