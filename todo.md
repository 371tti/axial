# Axial TODO

[対応順](#対応順) · [情報待ち](#情報待ち) · [新規報告を追記](#新規報告) · [設計仕様](axial-architecture.md)

## 対応順

上から順に進める。次の新規番号は #37。P0〜P3 は影響度を示し、着手順は依存関係を優先する。再設計に依存する不具合は、該当部分を更新してから残る症状に対処する。

[Window 管理](#window-管理) → [WMC](#wmc) → [リモートデスクトップ](#リモートデスクトップ) → [描画性能](#描画性能) → [Wayland・Shell](#wayland-と-shell)

### Window 管理

- [ ] **#21**　Window と Viewport を [World 上の整数 Rect](docs/wm.md#world-と-rect) に統一する。Seat ごとに操作先とフォーカスを分離し、同時操作は最新の確定位置に順次適用する。
- [ ] **#22 P1**　他の Seat や Viewport で操作したときにも[アニメーション](docs/rendering.md#animation)を反映する。入力判定には目標 Rect を使う。
- [ ] **#23 P1**　起動時にグリッド外の Window にカメラを合わせると位置がずれる。[中央グリッド](docs/wm.md#viewport-の中央グリッド領域)に揃え、最大化・全画面の位置を World 上に固定する。
- [ ] **#24 P1**　[方向キー](docs/wm.md#方向キーの操作)の長押し、修飾キー変更、各軸の後押し優先を統一する。`shortcuts` で方向フォーカスをマウスの `carry_resize` と別に設定できるようにし、設定例とガイドを更新する。
- [ ] **#16 P1**　[方向フォーカス](docs/wm.md#方向フォーカス)で Shift 付きの場合だけ完全に隠れた候補を除外する。両操作ともカメラ移動は最小限にする。

### WMC

- [ ] **#15**　[共通のコマンド入力欄](docs/wmc.md)を実装する。起動キーと初期文字列は `config.yaml`、編集操作と表示設定は `wmc.yaml` に分ける。
- [ ] **#17 P0**　文字列を範囲選択して `Ctrl+X` を押すとクラッシュする。切り取り処理を修正し、`foo_bar` などの名前も扱えるようにする。
- [ ] **#25 P1**　[検索と補完](docs/wmc.md#wmc-の検索と補完)で名前・PID・タグなどの項目名と値を補完する。同じ式ですでに選んだ Window を候補から除外する。
- [ ] **#26 P1**　成功したコマンドの[履歴](docs/wmc.md#wmc-の履歴)を Seat ごとに保持する。参照先の Window が破棄されたら、その ID を含む履歴を削除する。

### リモートデスクトップ

- [ ] **#14**　[RD サーバー](docs/remote-desktop.md)を別プロセスに分離する。
  - [ ] [Viewport 取得](docs/outputs.md#viewport-取得の内部インターフェイス)と [Seat 入力](docs/wayland.md#input)を共通化する。閲覧のみの接続には Seat を割り当てない。
  - [ ] 指定解像度での新規作成と既存 Viewport の共有に対応する。一時 Viewport は録画・閲覧を含む最後の利用が終わったときに削除する。
  - [ ] DMA-BUF と Vulkan Video AV1 で符号化・復号する。入力処理を映像から分離し、送信待ちの上限とビットレート調整を実装する。
- [ ] **#27**　[QUIC 接続とログイン](docs/remote-desktop.md#rd-サーバーの認証)を実装する。初回の鍵照合、専用アカウントの登録・変更、同時接続に対応する。
- [ ] **#28 P0**　#14・#27 の反映後、Windows で映像は更新されるのに入力が時々しか届かない問題に対処する。原因は未確定。

### 描画性能

- [ ] **#29**　[Viewport ごとの統計](docs/frames.md#viewport-ごとの描画計測)と `presentation-time` を実装する。GPU 完了と PageFlip 時刻を区別する。
- [ ] **#30 P2**　[再描画](docs/frames.md)を変更の影響がある Viewport に絞る。合成 FPS は維持し、サムネイルだけに映る Window の通知に `thumbnail_fps` を共用する。矩形単位の部分再描画は #29 の結果で判断する。
  - [Surface の commit](crates/axial-core/src/desktop.rs) で立つ `desktop.dirty` が[描画ループ](crates/axial-core/src/runtime.rs)で全画面に伝わる。GPU 負荷への寄与は未確定。

### Wayland と Shell

- [ ] **#31 P2**　[画面ロック](docs/wayland.md#画面ロック)をセッション全体に適用し、RD を含む入力・画面取得を制限する。
- [ ] **#36 P2**　[実画面の配置](docs/outputs.md#実画面の配置)を `wlr-output-management` で変更できるようにする。ポインタの境界判定と再接続時の位置復元に同じ配置を使う。仮想画面は対象外。
- [ ] **#32 P2**　[Window 単位のキャプチャ](docs/outputs.md#viewport-取得の内部インターフェイス)で Toplevel を指定できるようにし、Viewport 取得と転送処理を共用する。
- [ ] **#33 P2**　#31 に続き、Shell の自動ロックと動画再生向けに[アイドル通知と抑止](docs/wayland.md#アイドル通知と抑止)を実装する。
- [ ] **#34 P3**　#15 の WMC で [Shell と共有する配色](docs/wmc.md#配色)を読み込み、個別設定を優先する。

## 情報待ち

- [ ] **#1 P0**　特定の GUI が表示されない。**再現するアプリ名と起動条件待ち**。Zenity では再現せず。条件が分かり次第、同じアプリの SHM と DMA-BUF で取り込み・同期・解放の差を追う。

## 新規報告

この下に自由に追記してください。1 行でも構いません。既存の件は番号が分かれば添えてください。
