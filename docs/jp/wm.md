# World とウィンドウ操作

[English](../en/wm.md)

[設計の目次](architecture.md) · [入力判定](wayland.md#入力位置の判定) · [アニメーション](rendering.md#animation) · [WMC](wmc.md)

## World と Rect

World は全 Window が共有する二次元空間。単位はピクセル、右を +X、上を +Y とし、両軸で負の座標を許す。原点に特別な意味はない。空間全体を覆う Image は作らない。

```rust
struct Rect {
    x0: i64, y0: i64, // 左下
    x1: i64, y1: i64, // 右上
}
```

Window と Viewport の確定配置は同じ Rect で表す。範囲は `[x0, x1) × [y0, y1)`、幅と高さは両端の差から求める。幅・高さが正であることを確かめ、差分や移動量の演算でオーバーフローさせない。隣り合う矩形の共有辺は重なりに含めない。

## Window

Axial 本体は Toplevel の生成時に Wayland のオブジェクト ID から独立した `WindowId(u64)` を発行する。セッション全体で 1 から単調増加し、破棄済みの ID は再利用しない。上限に達した場合は発行に失敗する。同じ Toplevel の再マップでは ID を維持する。

Window は World に置く。特定の Viewport に所属せず、配置、重なり順、確定済みの内容をすべての Viewport で共有する。移動では Rect の両端に同量を加え、リサイズでは対象の辺を動かす。SurfaceTree 内の座標は変更しない。

- `Window.rect` は WM が決めた目標表示領域。クライアントの Buffer 寸法や応答のタイミングから Window や Viewport の位置を決め直さない。
- リサイズ可能ならサイズ制約の範囲でグリッドに揃え、対応するサイズを Configure で要求する。固定サイズの Window は実寸を保ち、位置を揃える。
- 要求を満たせない場合は、Surface のスケールや Window Geometry を反映した内容を通常の倍率で Rect 内に配置する。小さい内容は余白を許し、余白を埋めるための引き伸ばしは行わない。遷移中の一時的な拡縮は許す。
- 最大化はパネル予約分を除いた作業領域内のグリッドを、全画面は操作対象 Viewport の中央グリッド領域を埋める。操作時に一度だけ World 上の Rect を変更する。その後のカメラ移動、他の Viewport からの観測、Seat の切り替えによって再配置しない。復元時は元の Rect に戻す。Wayland に通知する最大化・全画面状態は別途扱う。

## Viewport と倍率

`Viewport.rect` は通常時に World から切り出す範囲。幅・高さは出力の設置方向を反映したピクセル寸法と一致させる。例えば 3840×2160 の出力を 90° 回転した場合、Viewport は 2160×3840 となる。Scanout Image のメモリ配置や回転処理とは区別する。

- 通常時は World の 1 px が出力の 1 px に対応する。System Scale は World 全体で共通とし、アプリの論理寸法を World のピクセルに換算するときに反映する。出力時に倍率を重ねて適用しない。
- Viewport ごとの恒久的なズーム倍率は設定しない。Mod 押下時は操作中の Viewport の中心を固定して上下左右に均等に表示範囲を広げる。ホイールでは現在の表示でポインタ直下にある World 上の点を固定して拡縮する。グリッドと枠は操作中の Viewport に表示し、枠は Mod 解放後に見える範囲を示す。パンは通常時の Rect を移動する。Mod 解放で移動後の Rect に等倍で戻る。ズームで出力バッファの寸法を変えない。
- World から左上原点・下向き正の表示座標へは、通常時の辺を `(x - viewport.x0, viewport.y1 - y)`、整数の画素番号を `(x - viewport.x0, viewport.y1 - 1 - y)` と変換する。Wayland の Surface ローカル座標はその規約を保つ。
- 遠方でも精度を保つため、World の整数座標の差を取ってから浮動小数点に変換する。非有限値・非正の倍率は拒否する。遠方の不可視矩形は f32 に変換する前に除外し、可視部分は描画に必要な精度を保つ。

## Viewport の中央グリッド領域

全 Viewport で World のグリッドを共有する。等倍の Viewport に収まる最大の整数マスの矩形を中央に置き、その左下を World のグリッド交点に合わせる。Viewport 自体の左下はグリッド線からずれてよい。カメラの移動量は各軸でグリッド幅・高さの整数倍とし、中央寄せでは目標に最も近い配置を選ぶ。

各軸の余りは出力寸法をその軸のグリッド寸法で割った余りとする。左右・上下に等分し、奇数なら右・上を 1 px 広くする。例えば 2160×3840 px の縦画面に 120×135 px のグリッドを使うと、18×28 マスの上下に 30 px ずつ残る。余白も Viewport の表示範囲に含む。

## Seat と Layout

各 Viewport では、そこに割り当てられた Seat がキーボードフォーカスを持つ Window の内側に枠を描く。複数の Seat が同じ Window を選んだ場合は枠を一つだけ描く。標準の枠は水色で、ズーム中も画面上で 2 px とする。[装飾 Shader](guide/settings.md#枠とグリッドのシェーダー) で外観を変更できる。枠は移動・リサイズ中の表示位置に追従する。最大化中は表示し、全画面中は隠す。ポップアップや IME 候補は枠の上に表示する。枠は入力判定、Window の寸法、個別 Window のキャプチャに影響しない。

別の Viewport から投影されたカーソルには Seat 名を添える。同じ Viewport を複数の Seat で操作する場合は、それぞれのカーソルに名前を表示する。予備 Seat には接続時に割り当てた利用名を使う。非表示のカーソルやカーソル除外のキャプチャには名前を描かない。

Seat は Viewport への割り当てと Window へのフォーカスを別々に持つ。操作対象の Viewport は Seat ごとに最大一つ。複数の Seat が同じ Viewport を操作でき、未割り当ての Seat と Seat のない Viewport も存在できる。割り当て変更でカメラを初期化しない。ポインタ、修飾キー、操作途中の状態は Seat ごとに独立させる。

実画面と外部バッファは同じ Layout、当たり判定、合成を使う。消費先が決めるのは描画要求、提出先、完了通知。WM は対象 Viewport と評価時刻から一時的な Layout を生成する。描画順は配列順とし、Depth Buffer や数値 Layer は使わない。Group・Element Registry・SceneGraph は導入しない。

## 複数 Seat の同時操作

同じ Window・Viewport に対する WM 操作を同時に許可する。操作中の Seat に対象を占有させず、WM がイベントループの処理順に Rect を更新する。対象 ID、操作モード、軸ごとに動かす辺、グリッド未満の移動残量は Seat ごとに保持する。

- 移動・パン・リサイズは毎回、最新の確定済み Rect に差分を適用する。リサイズの反対辺はその時点の位置に固定し、サイズ制約も毎回適用する。操作開始時の Rect で他の Seat の変更を上書きしない。
- 最大化・全画面・WMC の `call` は受理時に配置を確定する。進行中の操作は次の入力からその Rect を基準に続ける。Wayland の Grab・Serial、モーダル制約、WMC の revision 検証は維持する。

## WM と Core の境界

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

## Configure

Configure は非同期要求とし、応答待ちで EventLoop を停止しない。

```text
WM が目標 Rect を確定 → Configure → Client ACK → Buffer Commit → 表示内容の更新
```

ACK と Buffer Commit は区別する。応答まで直近の確定済み Content を使用する。新しい Buffer が届いても、進行中の補間を最初からやり直さない。サイズの扱いは [Window](#window) に従う。

複数 Client の応答を待ち合わせる Transaction・Timeout Engine は設けない。

## 修飾キーとマウス操作

操作説明の **Mod** は `shortcuts.mod` で指定する修飾キーを指す。既定の `Super` は左右どちらでも使える。`--mod`、`AXIAL_MOD`、YAML の順に優先する。端末起動の `shortcuts.terminal` は独立した設定で、既定は **Home + Enter**。

- Mod 中はポインタ位置を固定し、ボタンを押さずに相対移動でパンする。Ctrl でフォーカス中の Window を同伴し、Alt でリサイズする。Ctrl + Alt は両方を適用する。いずれもホイールでズームできる。
- 相対移動と Resize の蓄積値は一つの操作モードと対象 Window に属する。
- マウスの Modifier 操作は組み合わせが変化した時点で終了する。Resize は `resizing=false` を送り、次のモードへ残り量や保留サイズを持ち越さない。
- Client の XDG move / resize grab は Modifier 操作と別のライフサイクルを持つ。Grab 中は Modifier の変化で Client 操作を途中終了しない。
- Viewport 移動と Window の移動・Resize を同時に指定するモードは、同じ相対移動サンプルから独立したグリッド蓄積値を進める。

## 方向キーの操作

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

境界単位のパンと同伴移動は進行方向側の辺同士を比較する。Resize は動かす辺を起点に候補の両辺を探す。探索対象は最小化されていない通常ウィンドウと表示中の Viewport の境界で、直交軸に正の重なりがあるものを使う。操作対象自身を除く。同伴移動と Resize は現在の Viewport も候補に含める。方向側にある候補のうち最も近い境界を選び、進行方向にグリッド単位で切り上げる。該当候補がなければ状態を変えない。グリッド単位のパンと同伴移動はグリッド1単位、Resize は次のグリッド線を用いる。

境界単位の同伴移動は、位置変更後に正の面積で重なる最前面の通常ウィンドウを一つだけ選び、位置だけを交換する。重なり順、サイズ、最大化状態は変えず、交換の連鎖も起こさない。交換後は操作中の Window の新しい Rect に[方向フォーカス](#方向フォーカス)と同じ表示規則を適用する。交換がなければ Viewport は Window と同じ量だけ移動する。

矢印キー・マウス・アプリからの対話的なリサイズでは、幅・高さをそれぞれ最低 1 マスとする。アプリの最小寸法が大きければそちらを優先し、最大寸法が 1 マスに満たない軸は変更しない。

キーボード Resize は水平・垂直を独立に扱い、各軸で反対側の辺を固定する。上を押したまま下を押すと下辺固定で縮み、下から上なら上辺固定で縮む。左右も同様とする。各軸で最初に成功した拡張が動かす辺を決め、その辺の選択を Mod の解放まで保持する。Alt / Shift の切替では解除せず、逆方向は同じ辺の縮小に使う。保持辺はサイズ制約に伴うクランプでも変更しない。サイズ制約で失敗した拡張では辺を選択せず、その押下による変更も行わない。Resize の Esc 取消しは設けない。

### 方向フォーカス

1. フォーカス中の Window の中心（未フォーカス時は Viewport 中心）から指定方向の半平面に中心がある、最小化されていない通常 Window を候補とする。Viewport 外も含める。
2. 完全に隠れた Window を除く操作では、手前の最小化されていない Window 群の Rect の和集合が候補の Rect 全体を覆う場合だけ、その候補を除外する。World 上の確定済み Rect と重なり順で判定し、透明度や描画ピクセルは参照しない。
3. 直交軸に正の重なりがある候補を優先し、進行方向の対象辺までの距離、直交軸の中心距離、前面順、Window ID の昇順で選ぶ。
4. どちらの操作でも Window の位置とサイズは維持する。Mod 解放後の等倍 Viewport に対象の Rect 全体が収まるよう、各軸で必要最小限のグリッド数だけ Viewport を移動する。すでに収まる軸は動かさない。
5. Window の大きさやグリッドの制約で両辺を同時に表示できない軸では、操作軸なら指定方向の辺を優先し、直交軸なら中心が最も近くなる位置に合わせる。World の端では移動可能な範囲に制限する。両軸を中央寄せするには WMC の `move` を使う。
