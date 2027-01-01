# Axial TODO

[対応順](#対応順) · [調査と修正](#調査と修正) · [最適化](#最適化) · [実機確認待ち](#実機確認待ち) · [情報待ち](#情報待ち) · [新規報告](#新規報告)

## 対応順

次の新規番号は **#158**。P0〜P3 は影響度。完了した項目は外し、再発時は元の番号で再開する。

| 作業 | 順序 |
|---|---|
| Minecraft | #156 終了したプロセスと時刻を照合。#157 ゲームの入力経路と確定キーを確認 |
| テーマ | #148 TTY とログインマネージャーでアプリのライト・ダーク同期を実機確認 |
| GPU | #131 複数 GPU での同時出力・混在 Hz・帯域不足時の実機確認。#94 の自動選択も併せて確認 |
| マルチシート | #134 物理入力の共有・再割り当てとフォーカスを実機確認 → #129 手元と RD の切り替え → #154 グローバルショートカットの許可とキー記録を実機確認。#137 は GTK 3 側の対応待ち |
| 配置と操作 | #151 DMS の通知・トレイを実機確認 → #99 DMS から親を選んだときのダイアログ |
| IME | #127 Seat ごとの変換と #45 物理ロック中の RD を実機確認。#44 は Windows の記録が届き次第 P1 で並行調査 |
| 最適化 | #84 の計測条件で #117 アイドル → #85 GPU 同期 → #86 フレーム制御。#115 の整理は各変更と並行 |
| 画面取得 | #150 Flameshot の全画面と範囲選択をログインセッションで確認 |
| RD | #155 greetd の認証・切り替え・再接続を実機確認。#153 Android 端末で接続と操作を確認。#146 AV1 の再試行を実際の配信で比較。#91 の画面取得と合わせる |
| 採否を決める実験 | #132 背景 Blur の描画負荷 → #118 遮蔽時の負荷と再露出の比較 → #119 Direct Scanout → #120 カーソル・Overlay。#90・#95 の寿命確認と #91 の画面取得を共通の判断材料にする |
| ドキュメント | #133 設定アプリ・スマホ・キーボードで公開ページを確認 |

## 調査と修正

- [ ] **#131 P1 [複数 GPU に接続したモニターへの同時出力](docs/jp/development/outputs.md#描画-gpu-と表示経路)**　最初の目標は Intel の内蔵画面と NVIDIA の外部画面を同じ World で同時に使うこと。
  - [x] [描画 GPU と出力カードを別々に選択](docs/jp/development/outputs.md#描画-gpu-と表示経路)。出力カード 1 枚に対する直接描画・PRIME 共有・GPU 差分コピーと転送経路の診断を実装。
  - [x] **出力の選択**　描画 GPU は 1 台のまま、接続先をカードと端子の組で列挙する。同名端子を区別し、指定した画面を同時に使える組を優先する。経路・Format・Modifier は出力ごとに決める。
  - [x] **設定**　[Graphics → GPU and startup](docs/jp/configuration/displays.md#gpu-と起動時の出力) と `outputs` で使用端子・主画面・Hz・World 原点を指定。次回起動時に反映。
  - [ ] **実機での試用**　[設定画面で配置・回転と同期設定を試し](docs/jp/development/testing.md#gpu-と物理画面)、15 秒後の復元と確定後の再接続を 2 画面で確認する。
  - [x] **表示と復帰**　KMS の FD とイベント処理をカードごとに持つ。PageFlip は対応する出力の旧バッファだけを解放する。片側の切断・再接続、VT 復帰、画面配置の復元を扱う。
  - [x] **計測**　[出力別の統計](docs/jp/development/performance.md)で、表示用 GPU コピー量と画面取得を分離し、GPU 完了通知・表示の遅延と提出から表示までが 1 周期を超えた回数を集計。
  - [ ] **帯域不足**　#85・#86 と合わせて実際の期限超過を測る。遅い出力の未提出更新が最新にまとまり、他方の表示と入力を滞らせないか確認する。共有不可の組でのみ CPU 転送の費用を評価する。
  - [ ] **実機**　自動検出と固定構成を切り替えて再起動し、選んだ端子・主画面・Hz・World 原点を確認。Intel → NVIDIA の直接描画、NVIDIA → Intel の GPU コピーを確認。両カード同時に異なる Hz で片側だけを全面更新し、他方の応答、再接続・VT 復帰・画面共有を確認する。複数 CPU ソケットに GPU が分かれる環境ではソケット間の転送も比較する。

- [ ] **#137 P1 Wayland 版 GTK 3 の同一プロセスで Seat を替えたときの貼り付け**
  - [x] [GTK ケース](tests/cases/xwayland/test.py)で、操作元のキーと同じシリアルの `set_selection` が `seat0` に届く問題を修正。コピー先を操作元の Seat に戻し、他 Seat からは画像を取得できないことを確認。
  - [x] 操作元の `wl_seat` を取得していないアプリは主 Seat に書き込ませない。同じ GTK 3 プロセスが別 Seat のコピーを保持する場合の[回避策](docs/jp/troubleshooting/problems.md#gtk-clipboard)を掲載。
  - [x] Bob が PNG をコピー後、`seat0` が X11 から日本語を貼るケースを切り分け。GTK 3.24.52 は同一プロセスでは文字の形式を受け取っても画像を参照したまま `receive` を送らない。別プロセスへの貼り付けと Bob の PNG 保持を自動検証。
  - [ ] GTK 側がコピー元を Seat ごとに区別できるようになったら、同じプロセスでも両方の内容を保って貼り付けられるか確認する。
  - [x] **実機**　通常のコピー・貼り付けが機能する。

- [ ] **#115 P1 重複した処理と維持費に見合わない機能を整理**
  - [x] キー・WMC・Shell・MCP からの移動と復元で、フォーカス先と復元の判断を共有する。表示中の Window に対する不要な最小化解除を省く。
  - [x] 物理画面・RD・MCP で[表示用の合成結果を使える条件と読み戻し枠の判定](docs/jp/development/outputs.md#取得先の修復と変更通知)を共通化。カーソルの有無と DMA-BUF の直接転送を維持する。
  - [x] 局所的な無駄はその場で削る。[ボタン解放](src/input.rs)で転送しないときの操作前の hit 判定、[WMC 補完](crates/axial-management/src/command/search.rs)で空検索時の小文字化・絞り込みだけに使う文字列の複製・完全一致後の探索を省く。
  - [ ] Smithay の固定バージョンを更新する際、上流に取り込まれた InputOnly・XSettings・選択通知・Seat 判定のパッチを順次外す。すべて外れたら[ビルド時のパッチ処理](packaging/cargo.py)も削除する。
  - [ ] 性能専用の分岐は外した版と #84 で比較する。廃止する機能は本体・設定例・UI・文書からまとめて除き、残す操作を共通経路で確認する。

- [ ] **#133 P2 [GitHub Pages のドキュメント](plans/documentation.md)**
  - [x] 9 セクションの役割と Reference・API の境界を決定。日英の Markdown を原稿とする。
  - [x] 日英の原稿を移行。VitePress で動画、設定アプリのリンク先、検索と言語切り替えを確認。
  - [x] [文書 CI](.github/workflows/docs.yml) の生成・リンク検査と master 同期を確認し、GitHub Pages に公開する。
  - [ ] 公開後、設定アプリ・スマホ・キーボードから目的の節にたどり着けるか確認する。

## 最適化

[設計思想](docs/jp/development/principles.md) · [比較手順](docs/jp/development/performance.md#変更前後を比べる) · [差分更新の測定記録](https://github.com/371tti/axial/blob/40b7a2a291d9340a47f39269f2909df5198bca2e/docs/jp/development/experiments.md) · [CPU・GPU の比較記録](https://github.com/371tti/axial/blob/opt/cpu-energy/docs/jp/damage-benchmarks.md#branch-energy)

- 項目ごとに `dev` から `opt/*` を切って分岐点と比較し、採用分だけを個別に `dev` へマージする。CPU パッケージの計測は `opt/cpu-energy` を使う。
- 電力量・レイテンシ・処理量を分けて判断する。差がばらつきに収まる案は見送り、未計測は保留する。採否が決まったら実験用の切替・旧経路を除き、仕様変更は日英に反映する。
- 画質・解像度・FPS を一律に落とさない。描画 GPU 1 台・単一 Graphics Queue・同時提出 1 件を維持し、GPU 完了と出力ごとの PageFlip を分ける。

### 起床・待機・描画の削減

- [ ] **#117 P1 アイドル時の消費電力**
  - [x] [静止と通知のみを比較](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#occlusion-shm)。ヘッドレスでどちらも GPU 提出なし。静止は起床なし、通知のみは Wayland と期限で起床。
  - [x] **空の提出を省略**　通常の Surface 更新で表示中の画像と合成結果が同じ世代なら、既存のアイドル通知を使う。[完全遮蔽・部分遮蔽の比較](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#skip-empty-submit)
  - [ ] **実機**　Edge を Axial Settings で覆い、Presentation Feedback の有無、GPU 提出と PageFlip、再露出、複数画面、Explicit Sync を確認する。提出数の計測中は `debug damage` をオフにする。
  - [ ] 実機で #84・#94 と同じ条件で静止時の平均 W と操作再開時の初回表示遅延を比較する。入力・取得・アニメーションの再開を落とさない。

- [ ] **#85 P1 GPU 同期と CPU の待機**　[イベントループ](src/runtime.rs)・[同期条件](docs/jp/development/buffers.md)・[3 方式の提出と待機の比較](https://github.com/371tti/axial/blob/40b7a2a291d9340a47f39269f2909df5198bca2e/docs/jp/development/experiments.md#4k-合成のどこで待つか)
  - [x] 提出後だけ専用スレッドで Fence を待ち、完了時にイベントループを起こす。出力別の Flip 待ちと分離済み。
  - [ ] 提出 → GPU 完了通知 → KMS 提出 → PageFlip のどこで待つかを切り分け、重複した待機や起床があれば除く。タイムアウトだけでバッファを解放しない。
  - [ ] 実機で軽負荷・低クロック・異なる Hz の同時出力の起床数と提出から表示までの p95 を比較。VT 切替・終了・完了遅延で通知欠落や早期解放がないことを確認する。

- [ ] **#86 P1 フレームスケジューリング**　[描画と通知の規則](docs/jp/development/frames.md)・[需要判定](src/runtime/demand.rs)
  - [x] 画素が変わらない Frame Callback は GPU 提出や Flip なしで進める。
  - [x] 通常表示だけの描画で参照されない `due` 集合の作成を省く。アイドル期限と、同じ Surface が通常表示・サムネイル・取得先に重なるときの通知先と頻度は保つ。
  - [x] 同期優先度に基づく合成予定と、通知の配置方式・固定余裕の設定、WMC からの優先度変更を実装する。
  - [ ] 比較実験後に Spread・Batch・Hybrid の 3 方式を削除し、設定例・GUI・文書とテストも合わせて整理する。Immediate と固定余裕は残す。
  - [ ] 入力が連続する場合と物理出力・取得が競合する場合に、出力ごとの待ち時間と期限超過を調べる。PageFlip を基準に最新の更新をまとめ、取り残される出力や取得要求がないか確認する。
  - [ ] 実機で静止・通知のみ・完全遮蔽・サムネイルのみ・複数出力を比較する。通常範囲の動画と入力を遅らせず、復帰時の停止・二重通知・空回りを防ぐ。

### 採否を決める実験

負荷が大きい場面と適用頻度を先に測る。採用するまで専用設定や共通の抽象層を追加しない。

- [ ] **#132 P2 背景 Blur の低解像度化**　[参考にした ShojiWM の方式](https://bea4dev.github.io/ShojiWM/docs/configuration/effects/)をもとに `opt/blur-resolution` で比較。
  - [x] WMC の半径は 1〜512 px、既定は 32 px。等倍の線形補間と背景だけの段階的な縮小を実装し、[4K の GPU 時間](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#blur-resolution)を比較。文字・角丸・最終出力は等倍に保つ。
  - [x] [差分更新](crates/axial-core/src/damage.rs)・遮蔽判定・背景コピーの参照範囲を統一。端・奇数座標・重なる Blur・回転で部分更新と全面合成を照合。
  - [ ] **実機**　#84・#93 と合わせ、DMS の小さなパネルと大きな半透明 Window の移動を比較。iGPU の 4K/120 Hz を含め、背景コピー・縮小・再合成込みの GPU 時間 p95、期限超過率、電力量と細線のちらつきで採否を決める。

- [ ] **#118 P2 不透明な Window に隠れた描画を省く（Occlusion Culling）**
  - [x] **統合案の選定**　`opt/occlusion-world` を採用候補に決定。比較結果と取捨選択は `opt/occlusion-culling` の `docs/jp/occlusion-experiment.md#decision` にまとめた。
  - [x] **WM への統合**　可視領域を変更範囲と描画命令の選別に共用。移動中の遮蔽元 1 件を分離し、Blur の背景を保護する。[合成 32・転送 16 の測定](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#occlusion-wm)
  - [x] **World 共有の範囲**　等倍の Viewport は投影した形状を照合。異倍率と単独 Window 取得は個別計算。画像と履歴は独立させる。
  - [x] **採否**　[遮蔽時の SHM 再転送を修正して比較](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#occlusion-shm)。転送量・描画命令数の削減を理由に残す。GPU ボードの省電力効果は未確認。
  - [x] **ARGB の遮蔽**　Wayland の `opaque_region` の指定・変更・解除を描画時の遮蔽判定に反映。指定のない透過部分・角丸・Blur の入力は残す。[Axial Settings での比較](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#occlusion-argb)
  - [x] **完全遮蔽の実機確認**　不透明な Window で動画を完全に覆うと更新が止まる。
  - [x] **部分遮蔽**　同時更新の重なりを分割し、[Files の背後の L 字](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#occlusion-corner)を大きな矩形に戻さない。
  - [ ] **部分遮蔽の実機確認**　Edge の動画と背後の Codex を Files で部分的に覆う。両方が更新中でも、`debug damage` で静止した Files の内側まで青く塗り続けないことを確認する。
  - [ ] **正しさ**　隠した動画を再表示したときに最新の映像が出ることを確認。スクロール・散在更新・移動で全面合成と照合し、透過・角丸・Blur・独自 Shader・単独 Window 取得を含める。Frame Callback と消灯抑止の判定は変えない。
  - [ ] **実機確認**　#84 の条件で CPU 記録時間・GPU 時間・電力量・入力から表示までの遅延を測り、#90・#95 の同期と #91 の取得を確認する。維持費に見合う案だけ残す。

- [ ] **#119 P2 全画面の Direct Scanout**　[物理出力](docs/jp/development/outputs.md)
  - [ ] 不透明な全画面 Window の DMA-BUF を直接表示できる条件を調べる。形式・Modifier・回転・カーソル・装飾・キャプチャを考慮し、KMS の `TEST_ONLY` に通る場合に絞る。
  - [ ] 実機で GPU 合成との電力量・表示遅延を比較する。通知の出現、画面共有、ロック、VT、切断、Commit 失敗で表示が崩れず、走査中の画像を早期 Release しないことを確認する。

- [ ] **#120 P3 Hardware Cursor と Overlay Plane**
  - [ ] カーソル移動だけで起きる合成を測り、Cursor Plane の効果を先に調べる。動画などの Overlay Plane は別に測って採否を分ける。
  - [ ] 実機で回転・複数 Seat・名前タグ・Plane 不足・出力変更を確認する。#91 の取得先ごとのカーソル有無と重なり順を保ち、RD は合成済みの映像を送る。

## 実機確認待ち

実装と実機確認を分け、ここでは未確認の条件だけをチェックする。再現した不具合は同じ番号で「調査と修正」に戻す。

### RD・MCP の入力と共有

- [ ] **#155 P1 [greetd とログイン用 RD](docs/jp/integrations/greeter.md)**
  - [x] 専用のログイン画面、RD の排他操作、デスクトップへの接続の持ち越し防止。
  - [ ] 実機で DMS Greeter の PAM 認証、物理出力・VT 復帰、現地操作による RD 停止と再開、利用者の RD への再接続、ログアウト後のログイン画面復帰を確認する。
- [ ] **#153 P1 [Android 版 RD](docs/jp/integrations/rd.md#android)**
  - [x] Material 3 の接続先管理、鍵確認、ログイン、端末に合わせた解像度候補、AV1 再生、移動・折りたたみできる操作バー、タッチパッド、Viewport と Window のジェスチャー操作、Android IME と補助キー。
  - [ ] ARM64 実機で Wi-Fi 接続し、端末の AV1 デコーダー、Viewport のドラッグとピンチ、Window の移動とリサイズ、物理キーボードと日本語 IME での変換、縦横の操作バーの位置と拡大表示の復元、回転・画面ロック・回線断後の再接続を確認する。
- [ ] **#146 P2 [RD の AV1 読み戻し](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#avoided-work)**
  - [x] GPU の出力長で再試行を決め、送信する結果だけを読み戻す。Vulkan Video の拡張関数を初期化時に取得する。
  - [ ] 実際の配信で静止画面から動画へ切り替え、通常時と再試行時のコピー量・符号化時間を比較する。次のキーフレームを待たずに受信側の映像が更新されることを確認する。
- [ ] **#127 P1 手元・RD・MCP の [IME を Seat ごとに分離](docs/jp/integrations/desktop.md#fcitx5-と-mozc)**
  - [x] WMC と専用接続の仕組みを共通化。予備 Seat の貸し出し時に IME を接続し、返却時に変換と Grab を解除する。
  - [x] 入力欄と変換中の編集を操作元 Seat に結び付け、引き継ぎ時に前の変換を破棄する。GTK・Qt の起動時は Wayland の文字入力を優先する。
  - [x] 入力欄を引き継いだ直後に半角／全角や先頭文字が Fcitx5 の Grab より先に届く競合を、Seat ごとの期限付きキューで解消する。
  - [ ] RD と MCP で日本語と英数が断続的に連動して見える。実機で別プロセスと同じ入力欄を分け、フォーカス直後と通常時に片側だけ切り替え、両側の確定文字を確認する。トレイの表示と直接接続の入力状態は別に確認する。
  - [ ] 実機で Fcitx5 の `ShareInputState=No` を使い、手元の英数入力と RD 2 接続の別々の日本語変換を並行する。モード切替・候補・確定先、同じ入力欄での Viewport 切替、変換中の切断と再割り当てを確認する。
- [ ] **#45 P1 ロック中の独立 RD Seat と [IME](docs/jp/development/wayland.md#ime-切替中のキー)**　同一接続でロック前・中・解除後を比較。日本語と通常キーが使え、物理画面へ入力が漏れないこと。再現時は Fcitx5 の Grab・未処理キーの返送・アプリ受信を切り分ける。
### Window・設定・複数 Seat

- [ ] **#154 P2 グローバルショートカット**　[許可画面](docs/jp/configuration/input.md#アプリへの許可)で実アプリのキーを記録し、フォーカス外での発火、物理 Seat と RD・MCP の同時押下、画面ロックと接続し直したときの許可範囲を確認する。

- [ ] **#151 P1 [DMS の切断](docs/jp/integrations/desktop.md#クリップボード)**　文字選択の変更を繰り返した後の通常コピーで上限を超過し、20 回の接続エラー後に通知とトレイが止まる。
  - [x] DMS の主選択 Offer の蓄積を切り分け、通常のコピー履歴と他のクライアントの主選択を保つ。上限超過の接続と内訳を記録する。
  - [ ] ログインセッションで長時間使用後もコピー履歴・デスクトップ通知・トレイ・中クリック貼り付けが使えることを確認する。

- [ ] **#148 P1 TTY から起動するとアプリがライト・ダークの設定に追従しない**
  - [x] 直接起動と専用 D-Bus の起動環境を共通化し、Qt のテーマ指定を尊重する。[配色](docs/jp/configuration/appearance.md#配色と枠)が固定でも XSettings に GTK テーマの変更を送る。
  - [x] 隔離環境で GTK 3（X11）の Adwaita・Breeze と Qt 6（Wayland・X11）の明暗通知を往復確認。Qt の既存ウィンドウで背景色が変わらない場合と Wayland 版 GTK 3 のテーマ名が変わらない場合がある。
  - [ ] **実機**　両方のセッションで GTK・Qt の Wayland 版と Xwayland 版を開き、起動時の配色と起動後の双方向の切り替えを確認する。

- [ ] **#129 P1 Seat の寿命と互換配送**
  - [x] Viewport の付け替えと Seat 返却を区別する。切断を操作確定にせず、次の利用者に修飾状態を残さない。
  - [x] 単一 Seat の機器だけを転送し、全 Seat を取得して先頭しか使わないアプリには `single_seat_apps` を用意する。
  - [x] クリック・WMC・方向フォーカス・復元の操作権判定を統一する。全画面化・最大化で復元するときも、操作権を得る前に寸法を変更しない。競合時は入力元を奪わず、Window 消滅後のフォーカスを各 Seat で選ぶ。
  - [ ] **実機**　手元と RD で操作を切り替え、IME とドラッグの引き継ぎを確認する。フォーカス変更やロック後も他の Seat のコピー内容を取得できないこと。

- [ ] **#134 P1 物理キーボード・マウスの Seat 割り当て**
  - [x] [Input seats](docs/jp/configuration/input.md#機器の共有) で機器をまとめて表示し、複数 Seat への割り当てと改名を再読込。追加時は空き枠を使い、接続中の RD・MCP と競合させない。
  - [x] [共有機器の入力先](docs/jp/development/wayland.md#単一-seat-のアプリへの配送)をクリック・キー押下・Mod + F6 で選択。操作中は解放まで固定する。
  - [ ] 実機でキーボードを共有し、左右のマウスで別々の入力欄をクリック。修飾キーを押したままの切り替え・割り当て変更・改名でも二重入力や押しっぱなしがないこと、Mod + F6 でも切り替わることを確認する。
  - [ ] 実機で 2 組の同時押下・ドラッグ、画面間移動、抜き差し、VT 復帰とロック中の入力を確認する。

- [ ] **#99 P2 フォーカスとモーダル子**　DMS のタスクバーから親を選んでもモーダルダイアログが前面に残り、入力できることを確認する。
- [ ] **#83 P3 他 Seat のカーソル**　相手の Viewport の移動・ズーム中にポインターを動かし、枠との位置・色、端での名前タグの向き、共有開始・終了時の名前表示、テーマ変更後のタブ・アイコン・カーソルの視認性を確認する。

### 電力・複数出力

- [ ] **#84 P1 電力と応答性の実機比較**　[計測手順](docs/jp/development/performance.md#変更前後を比べる)
  - [x] 区間別の処理量・CPU 時間・電力量と出力別の提出・表示を集計できる。
  - [ ] Release で GPU・ドライバを記録し、輝度・出力設定・操作列を固定。通常／省電力の両モードで変更前後の順序を入れ替えて反復する。静止、ポインター、端末、パン・ズーム、動画＋静止画面、共有を分ける。
  - [ ] 操作区間の J、静止時の平均 W、出力別の入力→表示 p95・期限超過率を比較。機器全体・CPU パッケージ・GPU を分け、取得不能は N/A とする。
  - [ ] [描画順の差分](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#draw-order-gpu)の変更前後で、フォーカス移動、挿入・削除、通常の部分更新にかかる電力量と表示遅延を比較する。
- [ ] **#94 P2 ハイブリッド GPU**
  - [x] Vulkan 対応を先に検査。描画 GPU の明示選択と出力端子の指定を独立させる。
  - [x] [Graphics](docs/jp/configuration/displays.md#gpu-と起動時の出力) から自動選択・固定を切り替える。VRAM は表示のみに使う。
  - [ ] 内蔵パネルのみ、外部出力接続、Headless で自動選択と手動指定を切り替え、再起動後の GPU とアイドル電力を確認。異なる GPU に配線された端子を同一カードとして扱わないこと。
- [ ] **#92 P2 非更新側の Viewport**　片画面だけ更新し、他方の CPU 時間・提出数、Idle Inhibitor の可視性判定と消灯の抑止・解除を確認。重複する Layout・DrawList 構築の負荷が有意な場合だけ `opt/viewport-demand` を再評価し、旧位置の消去・再表示・アニメーション終端・通知・取得を守る。

### 同期・画面取得

- [ ] **#150 P1 [Flameshot などで画面を取得できない](docs/jp/integrations/sharing.md#スクリーンショット)**
  - [x] `grim` 単体は動くが `org.freedesktop.portal.Screenshot` が公開されない。Axial のポータル設定に wlr を指定し、隔離環境で Flameshot 15 の全画面・範囲選択とポータルの対話撮影を確認。
  - [ ] **実機**　更新後に再ログインし、横・縦の 2 画面で `flameshot gui` の選択位置と保存画像が一致することを確認。

- [ ] **#95 P1 [Wayland Explicit Sync](docs/jp/development/buffers.md#dma-buf-の待機と所有権)**
  - [ ] 対応クライアントの実際の利用を確認。暗黙同期との混在、Acquire 遅延、VT 復帰で表示が破損・停止しないことを確認し、#84 で比較する。
  - [ ] 物理出力と取得の同時利用、描画前の差し替え、GPU 使用中の破棄・切断、部分合成や #90 の描画省略で Release の早期通知・欠落・重複がないこと。
- [ ] **#90 P2 未使用画像の同期**　多数の静止 Window 上でポインター移動と動画を比較。未使用画像の初回利用・再 Attach・切断時の寿命を Synchronization Validation でも確認する。
- [ ] **#91 P2 [キャプチャの差分転送](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/damage-benchmarks.md#capture)**　同一解像度の複数 Viewport で初回と複数の取得先を試す。Portal・RD の静止と再開で物理画面と RD のカーソル表示、MCP の残像を確認。#95 と合わせて GPU 転送中の切断・再取得時の寿命、ロック時の画像と権限を確認する。

### 差分描画と視覚効果

- [ ] **#88 P1 [SHM 部分転送](docs/jp/development/buffers.md)**　端末の点滅カーソルとスクロールで CPU コピー量・GPU 転送量を比較し、高負荷でも早期 Release がないこと。
- [ ] **#89 P1 [矩形上限の決定](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/jp/rendering-optimization.md#上限の比較)**
  - [x] 画像転送は 16 矩形、合成は #118 で暫定 32 矩形。履歴は 8 世代。
  - [ ] #84 の条件で旧版（Surface 1・合成 8）と共通上限 8・16・32・64 を比較。同等なら小さい上限に統一し、複数の設定・経路は残さない。
  - [ ] 4K の対角の時計とカーソル、複数 Seat、半透明 Window の重なりで全面合成と画素を照合。`damage-square`・`damage-sparse` で CPU 記録時間と命令数を含め、全面更新が安くなる条件を測る。
- [ ] **#93 P2 [局所効果と Blur](docs/jp/development/rendering.md)**　補間中の Window、時刻依存 Shader、背景 Blur を別々に計測。DMS パネル・透過と Blur の重なり・起動終了アニメーションで欠けや停止後の余分な描画がないこと。
  - [x] **実装**　[WMC の `blur`](docs/jp/controls/wmc.md) でセッション全体・Window ごとの有効化と半径を指定。差分更新と遮蔽判定に同じ半径を使う。
  - [ ] **実機**　半透明 Window に `blur #ID 6px` を指定し、`blur off` → `blur on` で DMS とともに復帰すること。`blur #ID auto` でアプリ指定に戻ること。

## 情報待ち

- [ ] **#156 P1 Minecraft プレイ中の終了**　発生日時と、ゲームだけ閉じたかログイン画面に戻ったかを確認し、[セッションの記録](docs/jp/troubleshooting/problems.md#突然終了した)・GPU のログ・Java の例外を同じ時間帯で照合する。
- [ ] **#157 P1 Minecraft の日本語入力**　該当プロファイルの版、Mod、Seat、[ゲームの Protocol](docs/jp/troubleshooting/problems.md#minecraft-java-edition-で日本語が入力できない) を確認する。チャットで Mozc の切り替え、候補表示、Enter と Ctrl + M での確定、送信を切り分ける。
- [ ] **#44 P1 Windows 版 RD の半角／全角**　物理画面ロック中に ThinkPad E14 から接続。Enter 周辺の記号は復旧。半角／全角は押下ごとに送信 1 件だが、トグル対応後も初回だけ二重に切り替わり以降は効かない。Konsole でも再現し、Shell の手動切替は可能。
  - [ ] [Windows の計測](docs/jp/integrations/rd.md)で `kanji` の種類と、初回・以降の `keyboard_received`・`keyboard_down`・`keyboard` の増分を取得する。
  - [ ] 1 操作で押下 +1・総送信 +2 にならない場合は Windows の取得・変換を調べる。揃えば対象 Seat の evdev 41 と IME の切替回数を照合する。Konsole の Fcitx5 D-Bus 経路と #45 の Wayland 経路を分け、同じ接続で毎回 1 回ずつ切り替わることを確認する。
- [ ] **#97 P2 MCP から開くアプリの分離**　現在の独立 Viewport は同じ World を見る。明示指定がない場合に既存アプリへ合流しない別インスタンスで足りるか、World を分ける別ログインが必要かを確認する。

## 新規報告

この下に自由に追記してください。1 行でも構いません。既存の件は番号が分かれば添えてください。
