# Axial TODO

[対応順](#対応順) · [情報待ち](#情報待ち) · [新規報告を追記](#新規報告) · [設計仕様](axial-architecture.md)

## 対応順

上から順に進める。次の新規番号は #37。P0〜P3 は影響度を示し、着手順は依存関係を優先する。再設計に依存する不具合は、該当部分を更新してから残る症状に対処する。

現行の構造が仕様の実現や正しさの確認を難しくしている箇所は、責務と状態の持ち方から積極的に作り直す。旧実装との互換性は維持しない。

[描画性能](#描画性能) → [Wayland・Shell](#wayland-と-shell)

### 描画性能

- [ ] **#29**　[Viewport ごとの統計](docs/frames.md#viewport-ごとの描画計測)と `presentation-time` を実装する。GPU 完了と PageFlip 時刻を区別する。
- [ ] **#30 P2**　[再描画](docs/frames.md)を変更の影響がある Viewport に絞る。合成 FPS は維持し、サムネイルだけに映る Window の通知に `thumbnail_fps` を共用する。矩形単位の部分再描画は #29 の結果で判断する。
  - [Surface の commit](crates/axial-core/src/desktop.rs) で立つ `desktop.dirty` が[描画ループ](crates/axial-core/src/runtime.rs)で全画面に伝わる。GPU 負荷への寄与は未確定。

### Wayland と Shell

- [ ] **#31 P2**　[画面ロック](docs/wayland.md#画面ロック)をセッション全体に適用し、RD を含む入力・画面取得を制限する。
- [ ] **#36 P2**　[実画面の配置](docs/outputs.md#実画面の配置)を `wlr-output-management` で変更できるようにする。ポインタの境界判定と再接続時の位置復元に同じ配置を使う。仮想画面は対象外。
- [ ] **#32 P2**　[Window 単位のキャプチャ](docs/outputs.md#viewport-取得の内部インターフェイス)で Toplevel を指定できるようにし、Viewport 取得と転送処理を共用する。
- [ ] **#33 P2**　#31 に続き、Shell の自動ロックと動画再生向けに[アイドル通知と抑止](docs/wayland.md#アイドル通知と抑止)を実装する。

## 情報待ち

- [ ] **#28 P0**　旧 RD では Windows で映像は更新されるのに入力が時々しか届かなかった。[新しい RD](docs/remote-desktop.md) では画面取得待ちと入力を分離済み。Windows 実機での再現有無を確認し、残る場合は入力経路を調べる。
- [ ] **#1 P0**　特定の GUI が表示されない。**再現するアプリ名と起動条件待ち**。Zenity では再現せず。条件が分かり次第、同じアプリの SHM と DMA-BUF で取り込み・同期・解放の差を追う。

## 新規報告

この下に自由に追記してください。1 行でも構いません。既存の件は番号が分かれば添えてください。
