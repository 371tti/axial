# Axial Architecture

## 1. Overview

Axial は、2 次元論理空間上の矩形を合成する Vulkan ベースの Wayland Compositor である。

- Axis-Aligned Rectangle を基本プリミティブとする。
- Graphics Pipeline と GPU の固定機能を活用する。
- WM の操作体系・空間構成・描画表現を自由に変更可能とする。
- 状態の所有権を明確にし、論理状態の変更を Single Writer に限定する。
- 不要な抽象化・コピー・待機・特殊処理経路を導入しない。
- Protocol・GPU API・外部リソースの利用契約を守る。

本書は対話セッションとエージェント利用に共通する実装仕様を示す。
対象範囲を制限して複雑性そのものを減らす。

> **#21 再設計の状態**　§5 の座標・配置、§10 の補間、§15 の入力判定は合意した目標仕様。現行実装には画面座標での補間と主 Seat 専用の操作経路が残っている。[実装・実機確認の進捗](issue-report.md#合意後の反映)は別に記録する。

## 2. Crate Structure

```text
       axial-wm
           │
      axial-core
       /       \
axial-renderer  axial-wl
```

| Crate | 責務 |
|---|---|
| `axial-renderer` | GPU Resource、Texture、Shader、描画実行、GPU 同期 |
| `axial-wl` | Wayland Protocol、Surface、Input、Session、DRM/KMS |
| `axial-core` | EventLoop、WM API、描画入力生成、描画・表示の調停 |
| `axial-wm` | Layout、Interaction、Camera、Animation、Policy |
| `axial-management` | World のスナップショット、配置要求、IPC の形式と検証 |
| `axial-wmc` | UI 非依存の検索・補完、構文解析、配置計算、実行要求 |
| `axial-wmc-ui` | 別プロセスの Wayland 入力パネルと配置プレビュー |

Renderer と WL は互いに依存しない。Renderer は単独利用可能とし、Core は両者を統合する WM 開発用 Runtime Library とする。

Core は境界で必要な値・FD・ID を受け渡す。これらの受け渡しだけを目的とした汎用 Backend Interface や追加 Crate は導入しない。

## 3. State Ownership

| 状態 | 所有主体 |
|---|---|
| Protocol State / SurfaceTree / Window Role | WL / Smithay |
| Protocol Pending State | WL / Smithay |
| Seat / Focus / Grab / Output | WL |
| DRM Framebuffer / KMS 利用状態 | WL |
| Window Rect / Order / Viewport Rect / Animation | WM |
| Surface と現在の Texture の対応 | Core |
| 描画需要 / 提出と表示の対応 | Core |
| Texture / Pipeline / RenderTarget / GPU Submission | Renderer |

論理状態は単一の EventLoop 上で変更する。状態変更の途中で描画を開始しない。

WM の論理配置、WL の SurfaceTree、Core の Texture 対応から、描画直前に一時的な DrawList を生成する。Renderer は永続的な Scene を持たない。

```text
WM Layout ──────────────┐
WL SurfaceTree ─────────┼─ Core: DrawList ─ Renderer ─ KMS
Core Surface Texture ───┘
```

- 同じ論理状態を別の Registry に複製しない。
- 共有可変状態・連鎖的な変更通知・全体の状態世代管理を導入しない。
- GPU が実行中に参照するリソースとパラメータのみを利用終了まで固定する。
- Scene 全体の不変化、ArcSwap、永続 Snapshot は不要とする。

## 4. WM Runtime

操作説明の **Mod** は `shortcuts.mod` で指定する修飾キーを指す。既定の `Super` は左右どちらでも使える。`--mod`、`AXIAL_MOD`、YAML の順に優先する。端末起動の `shortcuts.terminal` は独立した設定で、既定は **Home + Enter**。

```rust
fn main() {
    axial_core::run(AxialWm::new());
}

trait WindowManager {
    fn update(
        &mut self,
        desktop: &DesktopView<'_>,
        event: Event,
    ) -> WmResponse;

    fn layout(
        &self,
        desktop: &DesktopView<'_>,
        now: Instant,
    ) -> Layout;
}
```

`update` は WM 内部の状態を変更し、Runtime・Protocol に対する要求を返す。`layout` は現在の配置を生成する副作用のない処理とする。

```rust
struct WmResponse {
    actions: Vec<Action>,
    input: InputDisposition,
}

enum Action {
    Focus(Option<WindowId>),
    Configure(WindowId, ConfigureRequest),
    Close(WindowId),
    Redraw,
}

enum InputDisposition {
    Forward,
    Consume,
}
```

型は設計上の概念を示すものであり、公開 API の厳密なシグネチャは実装時に確定する。

- WM は ID・値型・読み取り専用 View を使用する。
- Wayland Object・Vulkan Handle・Runtime 内部への可変参照を公開しない。
- WM 内部の配置変更を Command として表現する必要はない。
- `DesktopView` は呼び出し時に構築し、長期保持しない。
- 入力の消費・転送は WL の Grab・Serial・Seat の規則に従う。転送済みの押下と解放の整合性を維持する。
- Protocol 要求は対象 ID と状態を検証して適用する。

WM は同一プロセスから直接呼び出す。外部シェルは Wayland クライアントとして接続し、Agent は起動時に指定されたローカルソケットから入力と画像を要求する。どちらも状態変更を EventLoop に集約する。

### セッションとシェル

- アプリとシェルに同じ Wayland 接続先と IME 設定を渡す。親の X11、固定の Wayland FD、起動トークン、別ウィンドウの CLI 接続は継承しない。ホーム、アプリ設定、認証状態は利用者のものを使う。既存の別プロファイルは移動・削除しない。
- YAML の `shell` はセッション開始時に実行する argv。通常ウィンドウ起動と同じ処理で子プロセスを管理する。シェル終了後もセッションを維持する。
- `zwlr_layer_shell_v1` の Background、Bottom、通常ウィンドウ、Top、Overlay の順に合成する。Layer は出力の座標に固定し、WM カメラによる移動やズームを適用しない。ヒット判定は描画の逆順を用いる。
- パネルの予約領域を除いた矩形を通常配置・最大化に、出力全体を全画面表示に使う。キーボードの対話指定と既存の Grab を尊重する。

### Configure

Configure は非同期要求とし、応答待ちで EventLoop を停止しない。

```text
WM が目標 Rect を確定 → Configure → Client ACK → Buffer Commit → 表示内容の更新
```

ACK と Buffer Commit は区別する。応答まで直近の確定済み Content を使用する。新しい Buffer が届いても、進行中の補間を最初からやり直さない。サイズの扱いは §5 に従う。

複数 Client の応答を待ち合わせる Transaction・Timeout Engine は設けない。

### Interaction Gesture

- 相対移動と Resize の蓄積値は一つの操作モードと対象 Window に属する。
- マウスの Modifier 操作は組み合わせが変化した時点で終了する。Resize は `resizing=false` を送り、次のモードへ残り量や保留サイズを持ち越さない。
- Client の XDG move / resize grab は Modifier 操作と別のライフサイクルを持つ。Grab 中は Modifier の変化で Client 操作を途中終了しない。
- Viewport 移動と Window の移動・Resize を同時に指定するモードは、同じ相対移動サンプルから独立したグリッド蓄積値を進める。

### Directional Keyboard Operations

以下は既定の割り当て。YAML の `shortcuts` で Mod の物理キー、上下左右の方向キー、表の各操作のキーの組み合わせを変更できる。方向フォーカスの 2 操作は個別に割り当てられ、マウスの `carry_resize` に依存しない。割り当てを変更しても、押下・リピート・解放の規則は同じとする。

| 操作 | 既定の割り当て |
|---|---|
| Viewport 移動 / 境界まで移動 | Mod + 矢印 / Mod + Shift + 矢印 |
| Window の同伴移動 / 境界まで同伴移動 | Mod + Ctrl + 矢印 / Mod + Ctrl + Shift + 矢印 |
| Resize / 境界まで Resize | Mod + Alt + 矢印 / Mod + Alt + Shift + 矢印 |
| 方向フォーカス | Mod + Ctrl + Alt + 矢印 |
| 完全に隠れた Window を除く方向フォーカス | Mod + Ctrl + Alt + Shift + 矢印 |

- Seat ごとに矢印キーの押下時に即座に 1 回操作し、長押しは設定した遅延と速度でリピートする。Ctrl・Alt・Shift の変更だけでは操作を発生させず、次の押下またはリピートから新しい組み合わせを使う。
- 水平・垂直は独立し、斜め移動を許す。同じ軸の両方向を押している間は後から押した方向を優先する。そのキーを離すと、押し続けている先の方向に戻る。
- Mod 解放時に両軸の操作とリピートを終了する。WM が押下を消費した矢印キーは、Mod 解放後もそのキーを離すまでクライアントへ転送しない。解放イベントも WM が消費する。

境界単位のパンと同伴移動は進行方向側の辺同士を比較する。Resize は動かす辺を起点に候補の両辺を探す。探索対象は最小化されていない通常ウィンドウと物理 Viewport の境界で、直交軸に正の重なりがあるものを使う。操作対象自身を除く。同伴移動と Resize は現在の Viewport も候補に含める。方向側にある候補のうち最も近い境界を選び、進行方向にグリッド単位で切り上げる。該当候補がなければ状態を変えない。グリッド単位のパンと同伴移動はグリッド1単位、Resize は次のグリッド線を用いる。

境界単位の同伴移動は、位置変更後に正の面積で重なる最前面の通常ウィンドウを一つだけ選び、位置だけを交換する。重なり順、サイズ、最大化状態は変えず、交換の連鎖も起こさない。Viewport カメラはウィンドウの実際の位置差分だけ追従する。

キーボード Resize は水平・垂直を独立に扱い、各軸で反対側の辺を固定する。上を押したまま下を押すと下辺固定で縮み、下から上なら上辺固定で縮む。左右も同様とする。各軸で最初に成功した拡張が動かす辺を決め、その辺の選択を Mod の解放まで保持する。Alt / Shift の切替では解除せず、逆方向は同じ辺の縮小に使う。保持辺はサイズ制約に伴うクランプでも変更しない。サイズ制約で失敗した拡張では辺を選択せず、その押下による変更も行わない。Resize の Esc 取消しは設けない。

#### 方向フォーカス

1. フォーカス中の Window の中心（未フォーカス時は Viewport 中心）から指定方向の半平面に中心がある、最小化されていない通常 Window を候補とする。Viewport 外も含める。
2. 完全に隠れた Window を除く操作では、手前の最小化されていない Window 群の Rect の和集合が候補の Rect 全体を覆う場合だけ、その候補を除外する。World 上の確定済み Rect と重なり順で判定し、透明度や描画ピクセルは参照しない。
3. 直交軸に正の重なりがある候補を優先し、進行方向の対象辺までの距離、直交軸の中心距離、前面順、Window ID の昇順で選ぶ。
4. どちらの操作でも、対象の指定方向の辺が表示範囲に入る最小のグリッド移動を行う。直交軸が画面外なら、その軸も表示に必要な最小量だけ移動する。中央寄せには WMC の `move` を使う。

### Window Management Command（WMC）

起動時点の物理出力と Viewport を操作対象に固定する。標準構成では Axial が自身を別プロセスとして起動し、`axial-wmc-ui` のエントリポイントを実行する。UI は対象出力の Overlay Layer に KeyboardInteractivity::Exclusive で表示する。プレビューを World に登録しない。終了時は Wayland 接続の切断でレイヤーを取り除く。

設定は既定で `~/.config/axial/` に置く。

- `config.yaml` の `shortcuts` で、Axial 本体が受け付ける起動キーと各キーの初期入力文字列を指定する。
- `wmc.yaml` で入力欄のキーバインド、フォント・配色、検索・補完、履歴、プレビューを設定する。WMC が起動するたびに読み込み、Axial 本体の再起動なしで変更を反映する。

すべての起動キーで同じコマンド入力欄を開く。既定では Mod + M で `"move "`、Mod + C で `"call "`、Ctrl + / で空欄とする。末尾の空白を保ち、カーソルを末尾に置く。

コマンド名も含めて全文を編集できる。補完・プレビュー・実行は常に現在の入力内容から決める。例えば Mod + M で開いても `move` を `call` に書き換えれば、呼び出し操作に切り替わる。初期入力だけでは実行しない。

#### WMC の入力操作

次の割り当てはすべて `wmc.yaml` で変更できる。補完候補の表示中も各キーの役割は変わらない。

| 既定キー | 操作 |
|---|---|
| ↑ / ↓ | 古い履歴 / 新しい履歴を入力欄に呼び出す |
| Tab / Shift + Tab | 補完候補を順方向 / 逆方向に適用する |
| Enter | 現在のプレビューを一括適用する |
| Esc | 適用せずに閉じる |
| Ctrl + A | 全選択 |
| Ctrl + C / X / V | コピー / 切り取り / 貼り付け |
| Ctrl + Z / Y | 入力の取り消し / やり直し |
| Ctrl + ← / → | 単語単位で移動 |
| Shift + ← / → | 範囲選択 |
| Home / End | 行頭 / 行末へ移動 |

補完を繰り返すと、最初の検索文字列に対する候補を巡回する。毎回、入力欄の補完対象だけを置き換え、配置プレビューを更新する。履歴の呼び出しや補完だけでは配置を変更しない。実行時は現在の入力に対応する有効なプレビューを必要とする。

#### WMC の検索と補完

通常入力ではアプリ名・タイトル・実行ファイル名を横断検索する。文字列は大文字小文字を区別せず、完全一致、前方一致、部分一致の順に優先する。同順位なら操作中の Seat が直近にフォーカスした Window を優先する。

- 項目名と値の両方を補完する。対象は `name:`（表示名）、`app:`（App ID）、`title:`、`proc:`（実行ファイル名）、`pid:`、`tag:`、`type:`（種別）、`#`（Window ID）。空白で区切った条件はすべて満たすものに絞る。空白を含む値は引用符で囲む。
- 例えば `pi` から `pid:` を補完できる。`pid:` では候補 Window の実際の PID を示し、`pid:12` では `pid:1234` など数字が前方一致する候補を示す。PID と Window ID は完全一致を先に出す。同じ PID の Window も個別に表示し、タイトルと Window ID で区別する。
- 候補には一致した値と Window 参照を併記する。例えば `pid:1234 → Firefox#42` を補完すると、入力欄には `Firefox#42` が入る。空白や予約文字を含む名前は `"foo_bar"#42` のように引用する。実行時の識別には Window ID を使う。
- 配置式の他の箇所で参照済みの Window ID は候補から除外する。編集中の参照自体は除外の対象に含めず、削除した参照の Window は再び選択できる。

#### WMC の履歴

Axial 本体が Seat ごとにセッション中の履歴をメモリに保持する。WMC を閉じても履歴は残る。件数の上限は既定で 100 件とし、`wmc.yaml` で変更できる。

- 一括適用に成功したコマンドと、確定した参照先の `WindowId` を記録する。同一コマンドの再実行では既存の項目を最新に移す。上限を超えたら最も古い項目を削除する。
- Window の破棄時に、その ID を一つでも含む履歴項目を全 Seat から削除する。最小化や一時的な非表示では削除しない。
- 履歴をたどり始めた時点の入力を退避し、最新の項目からさらに新しい方向へ進むと退避した入力に戻す。

#### WMC の配置と実行

- `move` は対象の中心にカメラ中心を寄せ、最寄りのグリッドに丸める。対象の矩形を保持し、最小化を解除して前面化する。
- `call` はカメラを保持し、対象だけを現在の Viewport に配置する。単独ならグリッド領域全体を使う。最大化・全画面・最小化を解除し、記述順に前面へ積んで最後の対象をフォーカスする。対象外とは Swap しない。
- `call` の配置には §5 の等倍時の中央グリッド領域を使う。空白の最小寸法は 1×1 マス。全要素の長さが指定された軸で余ったマスは領域内の右・上に残す。最小寸法による超過は右・上に広げ、最大寸法違反は拒否する。
- 参照は §5 の `WindowId` で解決する。表示名は app ID の末尾、タイトル、実行名の順に採用する。PID は Wayland の接続資格情報から、実行名は取得可能な場合に /proc から得る。タグは xdg-toplevel-tag、種別 dialog はモーダルな子を指す。

プロセス間通信は継承した標準入出力の非公開パイプで、1 行 1 JSON とする。Core は入力中に状態が変わると revision を進め、背面から順に並ぶ Window、Viewport、Grid を送る。UI は `complete`、`parse`、`plan` で得た同一の Plan を描画し、実行操作で `execute` に渡す。配置には §5 の World 座標と Rect を用い、空白は ID なし、カメラ移動は destination ありで表す。

Core は適用直前に状態を再取得し、revision、対象、重複、座標範囲、グリッド、サイズ制約を検証する。失効時には最新状態と拒否理由を返し、再確定を待つ。成功時は同一イベント処理内で WM が一括更新し、Configure の応答は非同期に受ける。レイアウト木は残さない。[入力例](GUIDE.md#wmc)

## 5. Logical Space / Layout

### World と Rect

World は全 Window が共有する二次元空間。単位はピクセル、右を +X、上を +Y とし、両軸で負の座標を許す。原点に特別な意味はない。空間全体を覆う Image は作らない。

```rust
struct Rect {
    x0: i64, y0: i64, // 左下
    x1: i64, y1: i64, // 右上
}
```

Window と Viewport の確定配置は同じ Rect で表す。範囲は `[x0, x1) × [y0, y1)`、幅と高さは両端の差から求める。幅・高さが正であることを確かめ、差分や移動量の演算でオーバーフローさせない。隣り合う矩形の共有辺は重なりに含めない。

### Window

Axial 本体は Toplevel の生成時に Wayland のオブジェクト ID から独立した `WindowId(u64)` を発行する。セッション全体で 1 から単調増加し、破棄済みの ID は再利用しない。上限に達した場合は発行に失敗する。同じ Toplevel の再マップでは ID を維持する。

Window は World に置く。特定の Viewport に所属せず、配置、重なり順、確定済みの内容をすべての Viewport で共有する。移動では Rect の両端に同量を加え、リサイズでは対象の辺を動かす。SurfaceTree 内の座標は変更しない。

- `Window.rect` は WM が決めた目標表示領域。クライアントの Buffer 寸法や応答のタイミングから Window や Viewport の位置を決め直さない。
- リサイズ可能ならサイズ制約の範囲でグリッドに揃え、対応するサイズを Configure で要求する。固定サイズの Window は実寸を保ち、位置を揃える。
- 要求を満たせない場合は、Surface のスケールや Window Geometry を反映した内容を通常の倍率で Rect 内に配置する。小さい内容は余白を許し、余白を埋めるための引き伸ばしは行わない。遷移中の一時的な拡縮は許す。
- 最大化はパネル予約分を除いた作業領域内のグリッドを、全画面は操作対象 Viewport の中央グリッド領域を埋める。操作時に一度だけ World 上の Rect を変更する。その後のカメラ移動、他の Viewport からの観測、Seat の切り替えによって再配置しない。復元時は元の Rect に戻す。Wayland に通知する最大化・全画面状態は別途扱う。

### Viewport と倍率

`Viewport.rect` は通常時に World から切り出す範囲。幅・高さは出力の設置方向を反映したピクセル寸法と一致させる。例えば 3840×2160 の出力を 90° 回転した場合、Viewport は 2160×3840 となる。Scanout Image のメモリ配置や回転処理とは区別する。

- 通常時は World の 1 px が出力の 1 px に対応する。System Scale は World 全体で共通とし、アプリの論理寸法を World のピクセルに換算するときに反映する。出力時に倍率を重ねて適用しない。
- Viewport ごとの恒久的なズーム倍率は設定しない。Mod 操作中は一時的に観測範囲を広げ、ホイールで拡縮する。グリッドと枠は操作中の Viewport に表示し、枠は Mod 解放後に見える範囲を示す。パンは通常時の Rect を移動する。Mod 解放で移動後の Rect に等倍で戻る。ズームで出力バッファの寸法を変えない。
- World から左上原点・下向き正の表示座標へは、通常時の辺を `(x - viewport.x0, viewport.y1 - y)`、整数の画素番号を `(x - viewport.x0, viewport.y1 - 1 - y)` と変換する。Wayland の Surface ローカル座標はその規約を保つ。
- 遠方でも精度を保つため、World の整数座標の差を取ってから浮動小数点に変換する。非有限値・非正の倍率は拒否する。遠方の不可視矩形は f32 に変換する前に除外し、可視部分は描画に必要な精度を保つ。

### Viewport の中央グリッド領域

全 Viewport で World のグリッドを共有する。等倍の Viewport に収まる最大の整数マスの矩形を中央に置き、その左下を World のグリッド交点に合わせる。Viewport 自体の左下はグリッド線からずれてよい。カメラの移動量は各軸でグリッド幅・高さの整数倍とし、中央寄せでは目標に最も近い配置を選ぶ。

各軸の余りは出力寸法をその軸のグリッド寸法で割った余りとする。左右・上下に等分し、奇数なら右・上を 1 px 広くする。例えば 2160×3840 px の縦画面に 120×135 px のグリッドを使うと、18×28 マスの上下に 30 px ずつ残る。余白も Viewport の表示範囲に含む。

### Seat と Layout

Seat は Viewport への割り当てと Window へのフォーカスを別々に持つ。操作対象の Viewport は Seat ごとに最大一つ。複数の Seat が同じ Viewport を操作でき、未割り当ての Seat と Seat のない Viewport も存在できる。割り当て変更でカメラを初期化しない。ポインタ、修飾キー、操作途中の状態は Seat ごとに独立させる。

実画面と外部バッファは同じ Layout、当たり判定、合成を使う。消費先が決めるのは描画要求、提出先、完了通知。WM は対象 Viewport と評価時刻から一時的な Layout を生成する。描画順は配列順とし、Depth Buffer や数値 Layer は使わない。Group・Element Registry・SceneGraph は導入しない。

### 複数 Seat の同時操作

同じ Window・Viewport に対する WM 操作を同時に許可する。操作中の Seat に対象を占有させず、WM がイベントループの処理順に Rect を更新する。対象 ID、操作モード、軸ごとに動かす辺、グリッド未満の移動残量は Seat ごとに保持する。

- 移動・パン・リサイズは毎回、最新の確定済み Rect に差分を適用する。リサイズの反対辺はその時点の位置に固定し、サイズ制約も毎回適用する。操作開始時の Rect で他の Seat の変更を上書きしない。
- 最大化・全画面・WMC の `call` は受理時に配置を確定する。進行中の操作は次の入力からその Rect を基準に続ける。Wayland の Grab・Serial、モーダル制約、WMC の revision 検証は維持する。

## 6. Composition

Core は WM の Layout と WL の確定済み SurfaceTree を組み合わせ、Viewport 座標の DrawList を生成する。

```rust
struct DrawItem {
    rect: RenderRect,
    uv: [[f32; 2]; 4],
    content: Content,
    shader: ShaderId,
    parameters: Parameters,
}
```

- SurfaceTree は Smithay の順序付き Traversal を利用する。
- Buffer Transform・Buffer Scale・Surface Offset・Subsurface Position を反映する。
- XDG Window Geometry と Surface のローカル座標を区別する。
- Popup の座標・描画順序・Grab は Protocol の規則に従う。
- UV によって回転・反転・切り出しを表現する。
- Shader による変形を含む Visual Bounds で Viewport Culling を行う。
- Visual Bounds を保証できない描画は Culling しない。
- 同じ Texture を複数の DrawItem から参照可能とする。
- DrawList は実行直前に生成し、未実行の DrawList を蓄積しない。

論理形状と視覚的な変形は区別する。Shader が変形する場合も、描画契約と Bounds を WM が定義する。

### Surface の効果

`wp_alpha_modifier_v1` は Surface ごとに commit で確定し、線形・事前乗算済みの RGB と Alpha に同じ倍率を掛ける。入力領域は変えない。同期 Subsurface は親の commit まで待つ。

`ext_background_effect_v1` は合成先の GPU 内コピーが可能な場合に公開する。指定した領域を Surface 内に切り詰め、カメラとアニメーションを反映する。対象 Surface の描画直前に背景を保存し、物理画素上で 5×5 の加重平均を取る。中間画像は要求時に確保し、同じ寸法なら再利用する。CPU への読み戻しや画面共有の権限は不要。

## 7. State Update

独立した Transaction System は導入しない。Wayland の Pending State と同期 Subsurface の原子性は Smithay の状態確定機構を利用する。

```text
Protocol Commit
    → Smithay State Applied
    → Reflect All Related Surface Changes
    → Notify WM / Apply Actions
    → Invalidate
```

- Commit の通知と実際の状態確定を区別する。
- 同期 Subsurface の未確定状態を独立して描画しない。
- 確定した親子の Content・Geometry・Order をすべて反映してから描画可能とする。
- 確定した Buffer を処理する際は、読み取りと必要な割り当てを検証し、失敗した場合は不整合な状態を描画せず Protocol に適合する失敗処理を行う。
- WM は単一の `update` 内で複数 Window を変更できる。
- 描画前に複数の Commit が確定した場合、順序どおりに状態を反映し、最新の確定済み状態を描画する。

原子性は EventLoop の処理境界によって確保する。非同期処理や外部 Protocol 要求をまたぐ原子性・Rollback は提供しない。

## 8. Client Buffer / Texture

### Linux DMA-BUF

Vulkan で Sampled Image として取り込める FourCC と DRM modifier の組だけを通知する。クライアントから受け取った寸法、Plane、Offset、Stride を検証し、FD を複製して取り込む。DMA-BUF の内容を CPU で転送しない。レンダリング完了を待つための同期と、外部所有権の移譲を区別する。

単一 Plane の AR24 と XR24 を扱う。Vulkan への取り込み成功後に `wl_buffer` の作成成功を通知し、同じ Buffer への再 Attach では Image を再利用する。描画時に DMA-BUF の書き込み完了を示す sync file を取り出し、一時的な Vulkan Semaphore として GPU で待つ。Queue Family の所有権は FOREIGN から取得し、Sample 後に FOREIGN へ返す。

確定済み Surface と実行中の Submission が Texture を共有する。最後の参照が消えるまで対応する Buffer の利用権を維持する。未確定の Attach、再 Attach、複数 Surface、クライアント切断でも早期 Release や二重 Release を起こさない。利用権は `wl_buffer` 単位で管理し、クライアントは Release まで同じメモリを別名でも上書きしない。

### SHM

Core は Surface ごとの現在の Texture を保持する。Renderer は Texture の Image・Staging・Upload 状態を管理する。

Frame・FrameStream・FramePolicy・Content Registry は導入しない。

```text
Client SHM
    → CPU Copy into Renderer-owned Staging
    → GPU Upload
    → Sampled Image
```

新しい SHM Buffer が確定した時点で Client Memory を Renderer 所有の Staging にコピーする。Core は WL の読み取り処理と Renderer の Staging Allocation を接続する。

- Smithay の SHM 読み取り機構を利用し、Format・Extent・Stride・Offset・メモリ範囲を検証する。
- ARGB8888 / XRGB8888 を初期対応 Format とする。
- SHM プールは複数画像を格納できる。コピー対象の有効画素を1画像 64 MiB、コピー待ち合計 128 MiB までとし、プール全体のサイズと区別する。
- 初期実装では新たに確定した Buffer を全体コピーする。部分 Damage によるコピー最適化は行わない。
- 同じ `wl_buffer` の再 Attach も新たな Content として扱い、ID の一致だけでコピーを省略しない。
- 新たな Buffer の Attach を伴わない Commit は、既存のコピー済み Content を維持して確定した Surface State を反映する。
- NULL Buffer の Attach が確定した場合は Content を除去する。
- Client Memory を今後参照しないことを確認した時点で、WL が Buffer Release を処理する。未確定状態や複数 Surface での利用も考慮し、同じ Buffer の残存利用を無視しない。
- コピー済み Texture の寿命は `wl_buffer` の寿命から独立させる。

Texture は論理的に不変とし、更新時は参照を置き換える。
GPU Allocation は実際の利用完了後に再利用してよい。

GPU Upload は Texture が初めて描画される Submission に含める。独立した Upload Job Queue は持たない。描画前に置き換えられた未使用 Texture は破棄できる。

Upload 完了後は Staging を解放する。GPU が使用中の Texture と Staging は Submission が保持する。

### Resource Limits

Buffer Extent、Client ごとの Surface / Buffer / Protocol Resource 数、未処理 Frame Callback 数、Staging Memory、GPU Memory に有限の上限を設ける。

- 個々のサイズだけでなく、Current・Pending・InFlight を含む実際の総使用量を制限する。
- 計算時の整数 Overflow と割り当て失敗を処理する。
- 上限超過時は未処理要求を無制限に保持せず、該当する Protocol のエラー処理、または Client の切断を行う。
- 汎用 Backpressure / Admission Engine は導入しない。

## 9. Renderer

Renderer の入力は RenderTarget・DrawList・描画時刻である。Window・Surface・World を認識しない。

```rust
impl Renderer {
    fn render(
        &mut self,
        target: RenderTargetId,
        items: &[DrawItem],
        time: RenderTime,
    ) -> Result<(), RenderError>;

    fn poll_completion(&mut self) -> Result<Completion, RenderError>;
}
```

```text
Required Uploads
    → Graphics Pipeline
    → Ordered Draws
    → Hardware Blending
    → RenderTarget
```

- 単一 PhysicalDevice / LogicalDevice / Graphics Queue。
- GPU Submission は同時に 1 件まで。
- Vulkan Dynamic Rendering と Synchronization2 を使用する。
- 頂点は Vertex Shader 内で生成する。
- Rasterization・Clipping・Scissor・Blending は GPU の固定機能を使用する。
- 初期実装は通常の Descriptor Set と DrawItem ごとの Draw Call を許容する。
- 描画順序を変更する Batching は行わない。
- Viewport 全体を再描画する。

Upload・Draw・外部出力に必要な命令と Barrier を直接記録する。汎用 RenderGraph・Operation Graph・自動 Hazard Analysis は導入しない。

## 10. Shader / Animation

WM は起動時に信頼された Shader を登録できる。Shader は Slang から SPIR-V にコンパイルする。

共通 Interface は固定する。

- 矩形座標・UV
- Texture / Sampler
- 固定形式の Element Parameters
- Viewport Parameters
- 相対描画時刻

Shader Interface と必要な Device Limits を検証する。
Vertex Shader は頂点生成・座標変換・視覚的変形、Fragment Shader は Sampling・色変換・装飾・視覚効果を担当する。

描画結果の書き込みは Color Attachment に限定する。任意の Storage Buffer / Image 書き込み、Compute Shader、動的 Interface 生成は導入しない。Shader は信頼された WM のコードであり、外部 Shader を隔離する仕組みは設けない。

### Animation

Window と Viewport の幾何変化には同じ矩形補間を使う。操作を受け付けた時点で目標 Rect を確定する。描画のために毎フレーム論理座標を書き換えない。アニメーションを無効にしても WM の操作結果は変わらない。

1. 初回は変更前の矩形を開始値にする。遷移中の再操作では、その時刻の補間結果を端数ごと次の開始値にする。新しい移動量は直前の**目標**に加える。例えば X が 0 から 100 へ移動中に 40 で再度 +100 を入力すると、表示は 40 から 200 へ進む。
2. 対象ごとに開始矩形と開始時刻を保持する。終了値には対象の Rect を使い、操作中のズームでは通常の Rect から表示用の目標範囲を算出する。補間用の端数は確定した整数 Rect に書き戻さない。
3. 同一フレームでは共通の時刻を使い、Shader で四辺を `mix(from, target, easing(t))` により補間する。進捗は終了時に 1 とし、継続時間がゼロなら直ちに目標を使う。補間中も矩形の幅・高さを正に保つ。
4. Window の補間結果を各 Viewport の補間済みの観測範囲へ投影する。カメラだけが動くとき、個々の Window に遷移を作らない。Window の遷移はそれを見る全 Viewport で共有し、操作 Seat の切り替えで打ち切らない。

開始時に描画需要を発行する。`layout` の `next_frame` は各 Viewport で視覚的な変化が続く間だけ有効にする。経路の途中で画面に入る対象も考慮する。終了状態の表示に失敗した場合は再描画する。取得要求のない外部バッファへ連続描画は行わない。

Animation Engine・TransitionTable・Keyframe Registry は導入しない。

## 11. Color / Alpha

初期色域は sRGB とし、合成表現は Linear RGB + Premultiplied Alpha とする。

| 入力 | Alpha 表現 | Linear Premultiplied への変換 |
|---|---|---|
| XRGB8888 | Opaque | `Decode(RGB)`、Alpha = 1 |
| ARGB8888 | Premultiplied Encoded | `Decode(RGB / Alpha) * Alpha` |

Client Content は sRGB と仮定する。Alpha が 0 の場合は RGB を 0 とし、Alpha 自体には TransferFunction を適用しない。

ARGB8888 は UNORM Texture から取得し、Shader で明示的に変換する。初期 Sampling は Nearest に限定する。

固定機能による Premultiplied Source-over Blending：

```text
ColorBlendOp   = ADD
SrcColorFactor = ONE
DstColorFactor = ONE_MINUS_SRC_ALPHA
AlphaBlendOp   = ADD
SrcAlphaFactor = ONE
DstAlphaFactor = ONE_MINUS_SRC_ALPHA
```

Shader の出力は Linear Premultiplied とする。背景を含む最終画像は不透明とし、sRGB に符号化して Scanout する。

対象 GPU で sRGB Attachment と Export / Scanout の互換性が得られる場合は直接描画する。得られない場合は Linear Attachment と最終 Encode Pass を使用する。

初期実装では Phase 0 で一方の経路に固定する。両方の汎用切り替え機構は導入しない。TransferFunction の二重適用を禁止する。

HDR・広色域・ICC Profile・汎用 Color Management は扱わない。

## 12. GPU Synchronization / Lifetime

Renderer は単一の InFlight Submission を保持する。

```rust
struct Submission {
    // Fence, CommandBuffer, Descriptor and execution resources
    resources: Vec<ResourceRef>,
}
```

- GPU が使用する Texture・Staging・Pipeline・Descriptor・Target 等を完了まで保持する。
- 論理状態の更新によって提出済みの描画入力が変化しないようにする。
- GPU Completion は Fence の状態によって確認する。
- 初期実装は InFlight 時のみ EventLoop の Timer で Fence を非ブロッキング Poll する。Busy Loop は行わない。
- GPU Completion を待つために EventLoop を停止しない。
- Command Buffer・Descriptor・一時メモリは GPU 完了後に再利用する。

Barrier は固定された経路ごとに明示する。

```text
Host Write → Upload / Transfer Write → Shader Read
External Target Acquire → Color Attachment
Color Attachment → External Target Release
```

非 Coherent Host Memory では必要な Flush を行う。Image Layout・必要なアクセス同期・外部 Queue Family Ownership を Vulkan と対象 Driver の契約に従って処理する。

InFlight 1 や Fence 完了を理由に Memory Dependency を省略しない。

GPU Completion と KMS による利用終了は独立した条件である。

汎用 AccessState Engine・複数 Queue・Timeline Scheduler・固定フレーム数によるリソース解放は導入しない。

## 13. Physical Output

物理出力では同じ GPU の GBM、Vulkan、Atomic KMS を使う。

```text
GBM Scanout Buffer
    → DMA-BUF Import into Vulkan RenderTarget
    → DRM Framebuffer
    → Atomic KMS
    → Display
```

Renderer は RenderTarget の GPU Resource と GPU 利用状態を所有する。WL は DRM Framebuffer と KMS 利用状態を所有する。Core は Target ID の対応と利用順序を調停する。

### Capability

- `VK_EXT_physical_device_drm` により Vulkan と DRM Device を対応付ける。
- Rendering・External Memory Import・KMS Scanout の共通 Format / Modifier を検証する。
- Vulkan の External Image Format Capability と Plane Layout を取得する。
- DRM Framebuffer の Fourcc・Modifier・Plane・Pitch・Offset を正しく設定する。
- Modifier の内部構造を独自に解釈しない。
- FD の寿命と所有権移譲を RAII で管理する。

同一 DRM カード上の複数物理出力に対応する。単画面と複数画面の実機検証状況は [Issue #7](issue-report.md) で管理する。

### Multiple Outputs

`--output`、`--secondary`、`--hz` をすべて省略すると、起動時に選択した DRM カードで利用可能な接続画面を検出順に右へ並べる。画面ごとに最大画素数、次に最大リフレッシュレートの順でモードを選択する。明示された端子と周波数を優先する。

- 各 DRM Connector は固有の Output ID、Mode、物理寸法、Transform、Refresh Rate、Scanout Buffer と PageFlip 状態を持つ。
- 各物理 Output は独立した Viewport を通して、同じ論理 Window 空間を参照する。異なる Output が同じ論理領域を表示してよい。重複は複製表示として扱い、Window と Texture の状態を複製しない。
- Output ごとに `wl_output` を公開する。Output の有効化・無効化・Mode 変更は対象 Output の所有資源だけを更新し、別 Output の Scanout を停止しない。
- Output の Refresh Rate はその Output の描画期限にだけ適用する。異なる周期の Output を単一の共通 FrameClock に揃えず、待機中の Output に描画を強制しない。
- 物理画面は `seat0` を共有する。ポインタが上下左右の共有辺を越えると、その位置で接する画面へ入力先を移す。隣の画面がない部分では端に留める。Grab 中と Mod 操作中は画面を移らない。
- 複数 Output の GPU 描画と KMS 提出は Output ごとに独立した所有状態を持つ。共有 Queue は Submit を直列化するが、他 Output の PageFlip 完了を待って対象 Output の期限処理を止めない。

### 実画面の配置

[wlr-output-management-unstable-v1](https://wayland.app/protocols/wlr-output-management-unstable-v1) で Axial が管理する実画面の配置を取得・変更できるようにする。RD 専用の仮想画面や Headless は配置対象に含めない。RD から既存の実画面を共有しても、その画面の扱いは変わらない。

- 各実画面の左上位置と回転・スケール反映後の論理寸法で配置を表す。Wayland の右向き・下向き正の座標で負の位置も許可する。`wl_output`、`xdg-output`、ポインタの画面間移動は同じ配置を参照する。
- `set_position` が変更するのは実画面同士の位置関係だけとする。World 上の `Viewport.rect`、Window、Seat の割り当ては維持する。カメラのパンやズームも実画面の配置に影響しない。
- 初期対応は位置変更とする。`test` は配置を変更せずに検証し、`apply` は全画面分を一括で反映する。構成が古ければ `cancelled`、未対応の変更を含む場合は `failed` を返し、既存の配置を維持する。

### Output Hotplug

- 自動選択時は同じカードの新規端子を検出し、利用可能な画面を右端に追加する。明示指定時は起動時に選んだ端子の抜き差しのみを扱う。
- 切断時は対象の物理表示を止め、`wl_output` の公開を解除し、そのパネルと物理画面の共有を閉じる。Viewport と ID は保持する。
- 再接続時は起動時の条件で Mode を再選択し、`wl_output` を新規公開する。同一セッションでは同じ端子の設定済み位置を保持し、他の画面を検出順に並べ直さない。指定 Hz を満たせない出力は停止したままにする。画面共有は再選択を要する。
- 使用中のバッファは GPU と PageFlip の完了を確認するまで保持する。通知が欠落した場合も時間経過だけで再利用しない。

### Capture と Headless

#### Viewport 取得の内部インターフェイス

#14 の目標仕様では、Core に実画面・仮想画面で共通の取得処理を設ける。公開側で取得許可を確認し、対象を Viewport ID に、転送先を検証済みのバッファに解決する。映像取得に Seat の割り当ては要求しない。入力権限、Viewport の生成・破棄、映像の符号化はこのインターフェイスの対象外とする。

- 1 回の要求に対象 Viewport、カーソルの有無、転送先を渡す。Core は通常の合成経路を使い、Wayland オブジェクト、RD の接続やスロット番号を扱わない。
- 転送先を読み出せる時点でフレーム情報とともに完了を非同期で通知する。失敗や対象消失も要求元に返す。取得待ちで通常描画や入力を止めず、切断時も GPU が使用中のバッファは完了まで保持する。

外部公開には既存の [ext-image-capture-source-v1](https://wayland.app/protocols/ext-image-capture-source-v1) と [ext-image-copy-capture-v1](https://wayland.app/protocols/ext-image-copy-capture-v1) を優先する。許可された `wl_output` から取得元を選び、クライアントが提示した `wl_buffer` へ転送する。DMA-BUF は書き込み可能な形式・modifier の組だけを通知する。同じ機能のために独自プロトコルを追加しない。

Window 単位の取得には `ext_foreign_toplevel_image_capture_source_manager_v1` を使う。取得を許可された Toplevel 自体を取得元とし、他の Window が重なってもその内容を混ぜない。転送と[画面ロック](#画面ロック)の規則は Viewport 取得と共通にする。

#### 現行の読み戻し

物理出力 ID と仮想 Viewport ID を区別する。物理出力の取得要求は対象の Mode で受け付ける。実画面と共有する画像は当該出力の PageFlip 完了時に返す。カーソル除外の取得専用画像は画面へ提出せず、GPU 完了時に返す。異なる出力の完了順序には依存しない。

`render` と `render_with_readback` は同じ DrawList と描画コマンドを使う。要求時だけ色添付の書き込みから転送読み取りに同期し、KMS に所有権を返す前に最終画像を転送する。Fence 完了後に Frame ID と上から下に詰めた BGRA8 を渡す。取得結果は合成画像であり、物理パネルの表示完了を表さない。ホストへのコピー失敗は取得要求に返す。Device Lost は引き続きセッションの致命的エラーとする。

Headless は DRM、VT、libinput を開かず、同じ Wayland サーバーと Vulkan に接続する。GPU 完了を表示完了に用い、主画面の連続更新を指定 Hz に制限する。外部取得用の Viewport は単一のオフスクリーン Target を順に再利用する。追加画像で物理出力の Enter / Leave や KMS 所有権を変更しない。

Wayland キャプチャは現在 `wl_shm` の XRGB8888 に対応する。

### Double Buffering

RenderTarget は 2 枚、未完了の PageFlip は 1 件までとする。

```text
Available → Rendering → Ready → Queued → ScanningOut
    ↑                                          │
    └────── Replaced by a completed flip ──────┘
```

この図はライフサイクルを表し、GPU と KMS の状態を重複して保持する統合 State Registry を設けない。

- 初回 Modeset は有効な描画済み Target を用いて行う。初回には旧 Front が存在しない場合がある。
- GPU と KMS の双方から利用されていない Target のみを描画先に選択する。
- GPU 完了と外部 Ownership Release を確認してから Atomic KMS Commit を行う。
- Commit 成功時は新 Target を Queued とし、旧 Front は引き続き ScanningOut として扱う。
- PageFlip 完了時に新 Target を Front とし、置き換えられた旧 Front を再利用可能とする。
- KMS Commit 失敗時は旧 Front を維持する。新 Target は未 Queued であることを確認した場合のみ再利用できる。
- KMS の利用状態が不明な場合は Target を再利用せず、安全な停止に移行する。
- 初期構成・Mode 設定には Atomic Test Commit を利用する。

初期実装では GPU 完了前の KMS 提出、追加 Scanout Buffer、Direct Scanout、Hardware Overlay、Hardware Cursor を導入しない。

## 14. Scheduling / EventLoop

物理出力ごとに Surface・WM・Cursor の変更、可視アニメーションの継続、可視 Surface の Frame Callback、画面取得要求から描画需要を判断する。外部バッファへの描画は取得要求があるときだけ行う。双方に需要がある場合は交互に選び、外部の取得要求は到着順に処理する。GPU と PageFlip の完了待ちは対象の物理出力に限る。

変更が表示に影響する Viewport だけを再描画の対象とする。移動・縮小・消去では直前の描画範囲と変更後の範囲の両方を考慮する。描画可能になった時点で最新状態から Layout と DrawList を生成し、対象 Viewport の全面を合成する。矩形単位の部分再描画は計測で必要性を確認してから検討する。

- Submit 成功時に今回の需要を消費する。`layout.next_frame` が true の場合は次回の需要を維持する。
- Submit 後の状態変更は Dirty を再設定する。
- Submit / KMS Commit の失敗時は再描画需要を失わない。再試行には有限の間隔・回数を設ける。
- 通知可能な可視 Surface の Frame Callback だけが存在する場合も、初期実装では 1 回描画して進行させる。通知間隔の待機中や提出済みの Callback を描画需要に数えない。
- 非表示 Surface の Callback だけで描画を継続しない。

```text
EventLoop
    → Dispatch Wayland / Input / DRM / Timer
    → Reflect Committed State
    → Update WM / Apply Actions
    → Process GPU Completion / Presentation
    → Render If Possible
    → Wait For Events
```

GPU Completion と PageFlip は別の Event とする。PageFlip を継続描画の進行基準とし、独立した FrameClock・Deadline Prediction・Slack Scheduling は導入しない。

状態変更を処理する区間と描画を開始する区間を分離する。イベントの連続供給によって描画が永久に延期されないよう、Dispatch の処理量を制限する。

描画需要も未完了の実行もない場合は EventLoop を休止させ、GPU を実行しない。

### Viewport ごとの描画計測

Viewport ID と Frame ID で描画要求・GPU 提出・完了・表示を対応付ける。異なる出力の結果は混ぜない。計測できない値は `N/A` とする。

| 項目 | 計測内容 |
|---|---|
| 描画 FPS・件数 | 単位時間内の合成完了数。提出・GPU 完了・表示・破棄の件数を分ける |
| CPU | Layout・DrawList 構築と描画コマンド記録にかかった時間 |
| GPU | Vulkan Timestamp Query で測った合成時間。GPU 完了後に回収し、計測のために待機しない |
| 表示 | 同じ出力の PageFlip 時刻の差と、同一時計で測った GPU 提出から PageFlip までの時間 |
| 再描画理由 | Surface 更新、WM 操作、カーソル、アニメーション、Frame Callback、キャプチャなど。統合された要求の理由も残す |

物理出力の表示時刻には §15 と同じ PageFlip イベントを使う。取得専用フレームは物理表示の集計から除く。仮想出力の合成完了とリモート端末での表示は別の計測点とする。

オンスクリーン表示には対象 Viewport の解像度・リフレッシュレートと上記の統計を載せる。通常の描画時に直近の確定値を表示し、数値の更新だけで再描画やタイマー起床を要求しない。静止中は最後の表示値が残るため、無描画の確認には提出件数の差を使う。

## 15. Wayland / Input

Smithay を利用する。`wl_compositor`、`wl_shm`、`wl_subcompositor`、`wl_output`、`wl_seat`、`xdg_wm_base` に加え、シェルに `zwlr_layer_shell_v1`、`zxdg_output_manager_v1`、`ext_foreign_toplevel_list_v1` を提供する。GPU 共有の条件を満たす場合は `zwp_linux_dmabuf_v1` を公開する。xdg-decoration v1 と KDE server-decoration ではクライアント側の装飾を既定とし、Axial はタイトルバーや外枠を描画しない。

`wp_viewporter` の切り抜きと拡縮は Buffer Transform と Scale を適用した Surface 座標で扱う。出力先の寸法で描画と入力を判定し、サンプリング時には切り抜き範囲を Buffer 座標へ戻す。DMA-BUF の Y 反転は最後に適用する。

要求・イベント・エラー・オブジェクトの寿命は各 Wayland プロトコルの仕様に従う。必要な関連 Interface を含め、実装した Version の必須要件を満たす。未実装の Extension は公開しない。

前面化には Seat のフォーカスと入力シリアルを検証した有効期間 5 秒の単発トークンを使う。Seat の再割り当て時に失効させる。クリップボード管理 API は起動したシェル自身に限定する。

プロセスをまたぐ親子関係も同じ重なり順で扱う。親を持つ子は Viewport 中央に初期配置し、親の前面化時にはモーダルな子へのフォーカスを優先する。WM が消費した相対移動はアプリに送らない。

基本的な Toplevel・Popup・Subsurface・Cursor を扱う。Cursor は通常の描画経路で合成する。

### 画面ロック

[ext-session-lock-v1](https://wayland.app/protocols/ext-session-lock-v1) を使い、認証とロック画面 UI は外部クライアントに任せる。Axial はセッション全体のロック状態を管理する。

- ロック開始時に全 Seat から通常のクライアントへの入力を止め、全 Viewport で通常の内容を隠す。追加出力も含め、ロック画面がない出力は不透明な単色で覆う。全出力で切り替えを確認してから `locked` を通知する。
- ロック中は Window・Viewport の取得を禁止する。既存の配信も停止し、RD と Computer Use からの入力を受け付けない。
- ロッククライアントが異常終了してもロックを維持する。

### Shell からの Window 操作

設定から起動した Shell と同じ PID の接続に `zwlr_foreign_toplevel_manager_v1` v1 を公開する。一般 Client の一覧取得は `ext_foreign_toplevel_list_v1` を使う。Handle はマップ期間に限り有効とする。

主 Seat の Activate は Grab 中と排他的 Layer の表示中は受理しない。通常は対象を復元して前面へ出し、作業領域の中心に近いグリッド位置へカメラをアニメーション移動する。最大化・全画面では現在の表示位置を維持する。最小化解除だけではフォーカスを変更しない。

### Frame Callback

Frame Callback は次の描画内容の供給を促すための通知であり、Buffer Release や Presentation Feedback と同一視しない。

ズームアウトで等倍枠（`Viewport.rect`）の外に見える Window と、画面下の一覧に縮小表示する Window を **サムネイル（thumbnail）** と呼ぶ。全 Viewport を通して次の表を上から順に適用する。

| Window が映る領域 | 通知頻度 |
|---|---|
| いずれかの等倍枠に一部でも映る | 通常 |
| サムネイルでのみ映る | `thumbnail_fps` で制限 |
| どこにも映らない | 通知を保留 |

`thumbnail_fps` が正数なら各 Surface への通知を毎秒その回数までに制限し、`0` なら通知を保留する。`null` では画面下の一覧を非表示とし、ズームアウトで見える Window は通常頻度で更新する。

パンに伴って等倍の枠も移動する。枠内に入った Window はすぐに通常の通知頻度に戻す。間引くのは可視 Surface の `wl_surface.frame` の完了通知（`wl_callback.done`）で、未通知の要求は次に通知可能になるまで保持する。要求がなければ定期的に起床しない。

Viewport の合成 FPS にズームによる上限を設けない。カメラ操作やカーソルは通常どおり更新し、クライアントが独自に Commit した内容も通常どおり合成する。

物理出力は PageFlip 成功、ヘッドレスと仮想 Viewport は描画完了を通知の基準とする。

- 同一 Surface が物理画面と仮想画面に重なる場合、物理画面の通知を優先する。仮想画面は直近の物理描画対象に含まれない Surface の Callback を取得する。
- 物理画面同士の重複では、対象 Commit を描画する最初の Submission が Callback を取得する。他の画面は同じ Callback を再送せず、個別に GPU 利用参照を保持する。
- GPU 完了待ちと PageFlip 待ちの期限・Callback を分ける。物理画面の読み戻しが表示完了を待つ間は、同じ取得要求の管理領域を使う仮想キャプチャを延期する。
- Submission の対象となる可視 Surface のうち、通知可能な Surface の確定済み Callback を WL がまとめて取得し、対応する表示結果まで保持する。
- 表示成功時は該当 Callback を一度だけ通知し、提出後に確定した Callback は次回以降に処理する。
- 表示失敗時は未通知 Callback を次回の処理対象に戻す。破棄済み Surface 等の Callback は Protocol に従って処理する。
- 非表示 Surface の Callback は抑制し、再表示時に処理を再開する。
- 初期実装では Occlusion Culling を行わないため、完全遮蔽は判定しない。

Buffer Release は Client Memory の利用終了に基づいて独立に処理する。

### Presentation Feedback

[presentation-time](https://wayland.app/protocols/presentation-time) の各 Feedback 要求を対象 Surface の次の Commit に結び付ける。対応する更新の表示が確定したら `presented`、表示されずに置き換えられた場合や表示前に Surface が破棄された場合は `discarded` で一度だけ完了する。

物理出力では実際に更新を含む PageFlip の時刻を `clock_id` と整合する精度で保持する。複数出力に同じ更新が映る場合も、通知の基準は一つの出力に絞る。GPU 完了やキャプチャへのコピー完了を物理画面への表示として通知しない。統計表示を無効にしても通知は行う。

### Input

WL は Input Device・Seat・Serial・Focus・Grab を管理する。WM は操作の消費・Focus 方針・Window 操作を決定する。

#### Seat 単位の入力インターフェイス（#14 目標仕様）

物理デバイス、Wayland の仮想入力、RD からの入力は、入力元の境界で対象 Seat とイベントを確定し、共通の処理へ渡す。キー・ボタンの押下と解放、ポインタ移動、スクロールは Seat ごとに順序を保ち、同じ規則で WM 操作とクライアントへの転送を判断する。

Seat の事前確保、接続への貸し出し、Viewport への割り当ては Axial が管理する。外部入力はその接続に許可した Seat にだけ送る。未割り当て時に別の Seat や Viewport へ転送しない。同じ Viewport を操作する複数の Seat でも入力状態を分け、切断時は該当 Seat の押下を解放してから返却する。

外部公開には、許可した Seat への配送を保証できる既存の Wayland プロトコルを優先する。入力元ごとのプロトコルや接続方式は共通処理に持ち込まない。

#### 入力位置の判定

Core は WM の論理 Layout と WL の確定済み SurfaceTree から Hit Test を行う。

```text
Output Position
    → World Position (target viewport)
    → Window Position (target rect)
    → Surface-local Position
    → Input Region Test
```

- 描画順序の逆順で探索する。
- クリック、フォーカス移動、境界判定、グリッド操作には Window と Viewport の目標配置を使う。補間途中の矩形は入力判定に使用しない。例えば移動中の Window は到着位置でクリックでき、出発位置に残って見える部分では新たにヒットしない。
- Surface の入力領域、確定済み Content の配置、既存の Grab は引き続き尊重する。Shader の視覚効果だけで入力領域を広げない。
- 装飾・Popup・Subsurface・Input Region・Cursor の扱いを区別する。
- WM の操作判断は Protocol 上の Grab や Serial の規則を無効化しない。

## 16. Initialization / Error Handling

```text
Initialize → Active → Shutdown
```

起動時に Session・GPU・Output・Mode・Format / Modifier を確定する。初期化不能な構成では原因を明示して終了する。

一時的な KMS エラーは有限の再試行を許容する。継続不能な場合は安全に停止する。

Device Lost は致命的エラーとし、正常な GPU Completion として扱わない。
端子の切断は [Output Hotplug](#output-hotplug) に従う。DRM カード自体の取り外し・Session Revocation・継続不能な構成変更では新規描画と権限を失った KMS 操作を停止する。

終了時は Session の規則に従い、可能な範囲で Scanout を停止し、GPU・KMS・DRM Framebuffer の利用状態に応じてリソースを破棄する。

通常経路では `vkDeviceWaitIdle` を使用しない。正常終了時の GPU 完了待ちは許容する。Device Lost や権限喪失時に完了を無条件に仮定しない。

自動 Device Recovery・DeviceEpoch・復旧用画像バックアップは導入しない。

### Computer Use の境界

- 起動時にしか Seat を検出しない GUI のため、Shell 起動前に `preallocated_seats` 個の予備 wl_seat を公開する。Wayland 上の ID は固定し、利用名と入力先は実行時に割り当てる。切断で返却する。予約数は同時に貸し出せる入力 Seat 数だけを決める。
- 予備 Seat が 1 個以上（既定 1）のとき `$XDG_RUNTIME_DIR/axial-pool.sock` を開く。本人所有で非公開の XDG_RUNTIME_DIR を使い、同一ユーザー内で共有する。
- Seat ごとに Wayland の Keyboard、Pointer、Focus、Grab、Serial、押下中のキー・ボタン、カーソルを分離する。切断時は押下を解放する。物理 Seat の取得用接続から入力を受け付けない。
- 1 Seat につき 1 接続、未処理要求は 1 件。入出力待ちは接続側で行い、EventLoop にコマンドと応答先だけを渡す。キャプチャ連続要求と通常描画の両方に実行機会を与える。
- [操作とデータ形式](GUIDE.md#computer-use) を公開契約とする。

### リモートデスクトップ

#### 責務と接続

`axial-rd-server` は Axial 本体と別プロセスで動き、ネットワーク接続と映像の符号化を担当する。Axial 本体はネットワークを待ち受けない。クライアントは解像度を指定できる。リモート用の Viewport にも通常の合成と Shell を適用する。

#### RD サーバーの認証

サーバーは初回起動時に秘密鍵と自己署名証明書を生成して保存し、公開鍵の SHA-256 フィンガープリントを表示する。再起動後も同じ鍵を使う。

クライアントはユーザー名・パスワードを送る前に接続先を確認する。

- 初回はホスト名または IP アドレス、ポート、公開鍵のフィンガープリントを表示する。利用者がサーバー側の表示と照合して明示的に承認した場合だけ、その接続先の公開鍵を保存してログインに進む。
- 次回以降は保存済みの公開鍵と自動照合する。鍵が異なる場合は接続を拒否し、登録を上書きしない。鍵の変更時は利用者が旧登録を明示的に削除し、初回と同じ手順で確認する。

#### RD アカウント管理

Linux のユーザーとは独立した RD 専用アカウントを 1 件だけ管理する。登録と変更はサーバー側で行い、データベースや認証用の常駐サービスは設けない。

| 操作 | コマンド例 |
|---|---|
| 初回登録・パスワード変更 | `axial-rd-server passwd username` |
| サーバー起動 | `axial-rd-server 0.0.0.0` |
| クライアント接続 | `axial-rd-client username@192.168.1.10` |

登録・変更時は新しいパスワードを非表示で 2 回入力する。サーバーは設定を `~/.config/axial/rd.yaml` に、認証情報と鍵を同じディレクトリ配下の `rd/` に分けて保存する。

- `rd/account` にはユーザー名と、登録・変更ごとに新しいランダムなソルトを使った Argon2id ハッシュを保存する。
- `rd/server.key` に秘密鍵、`rd/server.crt` に自己署名証明書を保存する。認証情報と秘密鍵の読み書きは所有者に限る。
- クライアントはパスワードを保存しない。サーバーは認証失敗時に再試行の頻度を制限する。

#### RD ログイン

ユーザー名とパスワードで起動中の Axial Session へのアクセスを認証する。接続ごとのコード発行やホスト側の承認は不要とする。認証を含むすべての通信を暗号化する。

- 同じアカウントで複数端末から同時に接続できる。全接続がローカルと同じ World を共有し、新しい Viewport からも既存の Window にアクセスできる。
- 認証前には Viewport の一覧・映像を公開せず、作成や入力も受け付けない。

#### RD の Viewport 選択と切断

- 既定では指定解像度の一時 Viewport を作成し、同じ World を独立したカメラで見る。
- 認証後に既存の Viewport を明示的に選んだ場合だけ、そのカメラと解像度を共有する。接続時にカメラを初期化したり、解像度を変更したりしない。実画面と共有中にリモートからパンすると、実画面でも同じ範囲に移動する。
- 新規・既存ともに選択した Viewport ID を共通の取得処理に渡す。対象が消失した場合は通知し、別の Viewport に自動接続しない。
- 閲覧のみの接続は Seat を消費しない。操作する接続にだけ予備 Seat を 1 つ貸し出し、選択した Viewport に割り当てる。同じ Viewport に接続しても Seat は接続ごとに独立する。
- 切断時はその接続の映像取得を終了し、貸し出した Seat の押下を解放して返却する。自動削除の対象は RD が作成した一時 Viewport に限る。作成元が切断しても他の接続や録画などが利用中なら残し、最後の利用が終わった時点で削除する。World 上の Window は残す。
- 初期実装では再接続用に端末ごとのカメラ位置を保存しない。存続中の Viewport を再び選ぶと、その時点の表示範囲が映る。

#### セッションの処理

- **入力・制御** は同じイベントループで扱う。接続管理と設定変更を受け付け、入力は受信順に許可された [Seat の入力処理](#input) へ渡す。映像取得、GPU 処理、映像送信の完了を待たない。
- **映像** は独立して [Viewport の合成結果](#viewport-取得の内部インターフェイス) を取得し、符号化して送信する。静止中は同じ内容の取得と符号化を繰り返さない。
- 映像用バッファは固定数とする。処理が追いつかない場合は符号化前の古い未処理フレームを破棄し、最新の更新を残す。使用中のバッファは完了まで再利用しない。この破棄規則を入力イベントには適用しない。

#### RD の映像経路

両端とも `ash` から Vulkan Video を使う。RD の映像処理は FFmpeg、`vidr`、`wgpu`、`dav1d` に依存しない。

| 処理側 | 映像の流れ | 起動時に必要な機能 |
|---|---|---|
| サーバー | 合成済み Viewport → DMA-BUF → Compute Shader で NV12 に変換 → AV1 符号化 → QUIC | Vulkan Video AV1 ハードウェアエンコード |
| クライアント | QUIC → AV1 復号 → Shader で表示用に色変換 → 画面表示 | Vulkan Video AV1 ハードウェアデコード |

非圧縮フレームの転送と変換は GPU 内で完結させる。CPU は制御、通信、圧縮済みデータの受け渡しを担う。汎用キャプチャの SHM 経路は RD には使わない。

各端は自分の役割に必要な機能を起動時に確認する。非対応なら不足する機能を明示し、該当する RD プロセスの起動を中止する。ソフトウェアへのフォールバックは設けない。Axial 本体の起動に AV1 対応は要求しない。

#### RD の通信方式

セッションごとに [QUIC](https://www.rfc-editor.org/rfc/rfc9001.html) 接続を 1 本使う。ログイン・入力・制御は順序と再送を保証する双方向ストリーム、AV1 映像は再送しない [QUIC DATAGRAM](https://www.rfc-editor.org/rfc/rfc9221.html) で送る。

映像の送信待ちには上限を設ける。フレームを分割する前に、送信待ちの量と回線状況からフレーム単位で送信可否を判断し、符号化ビットレートを調整する。受信側は欠けたフレームを復号に渡さない。入力遅延、通信処理の CPU 使用率、映像の送信待ち時間を計測できるようにする。

## 17. Scope

| 項目 | 仕様 |
|---|---|
| コンポジタの PhysicalDevice / LogicalDevice / Graphics Queue | 各 1 |
| リモートデスクトップ | 別プロセス、入力・制御と映像処理を分離、AV1 映像 |
| GPU InFlight / EventLoop | 各 1 |
| Output / Seat | 同一カード上の物理出力群または Headless 1、予備 Seat は指定数 |
| Logical Space / Viewport | 空間 1、Viewport 数は Seat 予約数から独立 |
| Client Buffer | SHM / Linux DMA-BUF / Single Pixel |
| Scanout | GBM / DMA-BUF Import / Atomic KMS |
| Scanout Buffer | 物理出力ごとに 2 枚 |
| State Management | Single Writer |
| Composition | 一時的な DrawList |
| Scheduling | Dirty Flag / PageFlip |
| Descriptor | 通常の Descriptor Set |
| Sampling | Nearest |
| Color | Linear Premultiplied / sRGB |
| WM | 同一 Process |
| Animation | WM / Shader Parameters |

### 非対応・非導入事項

- Explicit Sync Protocol
- 複数 GPU にまたがる物理出力
- Fractional Scaling Protocol
- FIFO / Commit Timing Protocol / XWayland
- Direct Scanout / Hardware Overlay / Hardware Cursor
- 矩形単位の Damage Tracking / Occlusion Culling
- Compute 合成 / HDR / ICC Profile / 広色域
- Bindless / 大規模 Instancing / Texture Atlas
- WM IPC / Hot Reload / GPU Device Recovery
- 永続 Scene / ECS / 汎用 SceneGraph / RenderGraph
- 汎用 Transaction / Frame Queue / Resource Hazard Engine

非対応機能のための Placeholder・Trait・Registry・設定項目は作らない。

## 18. Implementation Order

### Phase 0 — Hardware Verification

- Vulkan と DRM Device の対応付け。
- 必須 Feature と External Memory Capability の検証。
- RenderTarget の Export と DRM Framebuffer の作成。
- Atomic KMS による実機表示と Double Buffering。
- GPU と KMS の Ownership / Layout / Lifetime の検証。
- sRGB 出力経路の確定。

最初に最大の環境依存リスクを解消する。この段階では WM や汎用 Renderer を構築する必要はない。

### Phase 1 — Renderer

- Texture Upload・矩形・UV・Draw Order。
- Linear Premultiplied Alpha Blending。
- 単一 Submission・Fence・Resource Lifetime。
- Wayland に依存しない Offscreen Rendering の検証。

### Phase 2 — Minimal Compositor

- Smithay・EventLoop・SHM Surface。
- XDG Shell・Popup・Subsurface。
- Input・Focus・Cursor。
- Buffer Release・Frame Callback。
- 物理 Output への表示と有限の Resource Limits。

### Phase 3 — Axial WM

- i64 Logical Space・Camera。
- 自由な Window Placement と Interaction。
- 固定 Interface の Custom Shader・Animation。

### Phase 4 — Desktop / Agent

- セッションの起動環境と外部シェル。パネルの配置、入力、予約領域を確認する。
- 実際の EGL / Vulkan クライアントで DMA-BUF の取り込み、表示、再利用を確認する。
- 同じ画面の描画と取得、同一または異なる Viewport に割り当てた複数 Seat での入力・画像・切断を確認する。

### Phase 5 — Multiple Physical Outputs の実機検証

- DRM Connector ごとの Output / Camera / Seat Input 対応。
- Output ごとの RenderTarget、Scanout、PageFlip、Refresh Rate。
- Output Hotplug、Mode 変更、Rotation。
- 同一論理領域を表示する Output の重複と独立更新。

## 19. Acceptance Criteria

- [ ] 対象 GPU / Output で Vulkan から Atomic KMS への表示が成立する。
- [ ] SHM Client の表示・移動・Resize ができる。
- [ ] 同期 Subsurface の関連状態が途中経過を表示せず反映される。
- [ ] Popup・Focus・Grab・Input Region・Cursor が整合する。
- [ ] Buffer Release 後の Client Memory 再利用が安全である。同一 Buffer の再 Attach・複数利用・Detach・破棄も確認する。
- [ ] GPU 実行中の Texture 置換・Window 破棄が安全である。
- [ ] 非表示 Surface の再表示と Frame Callback の進行が正常である。
- [ ] 提出後の Commit に対する Frame Callback を早期通知しない。
- [ ] Camera の遠方移動、拡大縮小、座標 Overflow を検証する。
- [ ] Alpha 0、半透明合成、描画順序、sRGB 出力が参照値と整合する。
- [ ] 静止画面で不要な GPU Submission を継続しない。
- [ ] 同じ Window を二つの Viewport から見て、Window の移動は両方に、カメラの移動は対象だけに反映される。最大化・全画面後も同じ規則を守る。
- [ ] 補間中の連続操作で表示が飛ばず、アニメーション有無で最終 Rect と入力判定が一致する。終了状態が表示される。
- [ ] 過剰な Client 供給や割り当て失敗時にも使用量が無制限に増加しない。
- [ ] KMS Commit 失敗時に ScanningOut / Queued Target を再利用しない。
- [ ] Vulkan Validation Layer で未解決のエラーがない。
- [ ] Custom Shader と Animation によって Axial 固有の表現が可能である。
- [ ] シェルの重なり順、クリック対象、予約領域、最大化・全画面化が一致する。
- [ ] EGL / Vulkan クライアントの DMA-BUF を再利用しても同期や描画が破綻しない。
- [ ] 主画面の取得権限と追加 Seat の入力を分離し、切断時に押下を解放する。
- [ ] 複数 Viewport の同時要求で画像が混在せず、物理表示の進行も止まらない。
- [ ] 複数物理 Output が独立した Mode、Refresh Rate、PageFlip で動き、同じ論理領域の重複表示でも同期状態が混ざらない。
- [ ] 端子の追加・切断・再接続で他画面の表示と入力を維持し、切断前のバッファを早期再利用しない。
- [ ] リモート接続で連続映像と入力を確認し、切断後に予備 Seat を再利用できる。

Validation Layer の成功だけで外部同期や Protocol の正当性が保証されるわけではない。実機試験と失敗経路の試験も行う。

## 20. Design Invariants

1. 各論理状態には唯一の所有主体が存在する。
2. 論理状態の変更は Single Writer に限定する。
3. 確定済みの状態のみを使用し、関連する状態更新の途中で描画しない。
4. 描画入力は必要になった時点で生成する。
5. GPU が参照する内容は利用終了まで変更・破棄しない。
6. Client Buffer・GPU Execution・Physical Presentation の寿命を区別する。
7. リソースの再利用は実際の利用完了に基づく。
8. 描画需要がない場合は描画せず、未実行の描画 Job を蓄積しない。
9. 不要なコピー・待機・中間表現を導入しない。
10. Protocol と GPU API の正当性を単純化の対象にしない。
11. 具体的な要求の存在しない機構を導入しない。

```text
WM       = Policy / Logical Space
Core     = Runtime / Coordination
WL       = Protocol / Device I/O
Renderer = Resources / Draw Execution
```

## References

実装時には採用した Smithay のバージョン、対象 Vulkan Driver、Linux DRM/KMS の仕様を確認する。

- [Wayland Protocol Specification](https://wayland.freedesktop.org/docs/html/apa.html)
- [Smithay — Wayland Compositor](https://docs.rs/smithay/latest/smithay/wayland/compositor/)
- [Smithay — DRM Backend](https://smithay.github.io/smithay/smithay/backend/drm/index.html)
- [Vulkan Specification — Synchronization and Cache Control](https://docs.vulkan.org/spec/latest/chapters/synchronization.html)
- [Vulkan Specification — Additional Capabilities](https://docs.vulkan.org/spec/latest/chapters/capabilities.html)
- [Linux DRM/KMS Documentation](https://docs.kernel.org/gpu/drm-kms.html)

本書は設計仕様であり、実装済み・動作検証済みであることを示すものではない。
