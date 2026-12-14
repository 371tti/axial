# Issue tracker

優先度は、データ破損や基本操作への影響、後続機能の依存関係、影響範囲で決める。P0 は正確性とクラッシュ、P1 は標準操作とアプリ互換性、P2 は機能拡張、P3 は表示上の改善を指す。各項目は依存する上位項目から順に着手する。

## 優先順位

| 順位 | 優先度 | Issue | 完了条件 |
|---:|:---:|---|---|
| 1 | P0 | GUI ライブラリによる描画失敗と Buffer 参照・同期 | SHM / DMA-BUF の契約と所有権を整理し、対応形式のアプリを描画できる。GPU 同期中の早期解放がない。 |
| 2 | P0 | Viewport と Window 操作ロジックの整理 | カメラ、Window 配置、入力変換が一貫し、操作の組み合わせで状態が壊れない。 |
| 3 | P1 | 複数モニター、重複 Viewport、異なる Refresh Rate | 出力ごとの寸法・周期・Viewport 所有権と重複領域の挙動を仕様化し、独立して表示できる。 |
| 4 | P1 | Seat / Viewport 枠の事前確保 | 設定で枠数だけを指定し、起動時に必要数を作る。名前や枠の利用先は固定せず、実行時に選べる。 |
| 5 | P1 | Shell と Window の通知、アプリへのフォーカス要求 | Shell が Window 一覧と状態を得られ、対象 Window の要求からその位置へカメラを移動できる。 |
| 6 | P1 | Shell 向け API の不足 | Layer、出力、Window、入力、起動に必要な API を実装状況とともに確定し、Shell が必要な操作を行える。 |
| 7 | P2 | Wayland API 実装範囲 | 必須・任意 Protocol と対応状況、未対応時の優先順位を一覧化し、必要な不足を実装する。 |
| 8 | P2 | Viewport 外 Window のサムネイルと低 FPS | 設定可能な頻度で安全に画像を更新し、Viewport 外の Window を選択可能にする。 |
| 9 | P2 | 複数 Seat / Viewport のリモート操作基盤 | Viewport ごとの画像、入力、アクセス範囲、ライフサイクルが明確な API を提供する。 |
| 10 | P2 | Viewport 生成・操作用の小型 GUI | Axial 上で追加 Viewport を生成し、選択・移動・操作できる。 |
| 11 | P3 | Viewport 枠と名前の表示 | 各 Viewport の枠と識別名を視認でき、重なり順を設定できる。 |

## 対応順と進捗

- [ ] P0 GUI Buffer と同期の再点検（進行中）
  - SHM Attach 境界で寸法、stride、offset、範囲、積算サイズを検査し、整数 overflow を拒否する変更を実装済み。ワークスペースのビルド成功。GUI toolkit ごとの描画互換性と DMA-BUF 同期・寿命は未検証。
- [ ] P0 Viewport / Window 操作の再設計（進行中）
  - 操作モード変更時に Modifier 操作を終了し、Resize の蓄積状態と終了通知を次モードへ持ち越さないよう修正。Client XDG Grab は維持。仕様書に操作境界を追記。全操作組合せの見直しは継続。
- [ ] P1 マルチモニターと Refresh Rate（設計済み、実装待ち）
  - Output ごとの Camera / PageFlip / Refresh Rate、重複表示、Input の割当、Hotplug の規則を設計書へ追加。Runtime が単一 KMS Output 前提のため実装は未着手。
- [ ] P1 Seat / Viewport プールの設定と起動時確保（進行中）
  - YAML `viewport_slots` で枠数だけを指定し、起動時に内部 ID の Seat / Viewport / Socket を準備する。クライアントによる空き枠の選択・割当動作は未検証。
- [ ] P1 Shell の Window 一覧・フォーカス要求
- [ ] P1 Shell API の範囲決定と実装
- [ ] P2 Wayland Protocol 対応表と不足実装
- [ ] P2 Viewport 外 Window の表示頻度・サムネイル
- [ ] P2 リモート操作向け複数 Seat / Viewport API
- [ ] P2 Viewport 操作 GUI
- [ ] P3 Viewport 枠と名前

各項目は実装時に仕様書へ不変条件を反映し、該当するビルド・動作確認後に完了へ変更する。ユーザーが実機で確認する必要がある表示品質は、実機確認前に完了扱いにしない。
