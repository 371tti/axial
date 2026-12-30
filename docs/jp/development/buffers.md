# 画像の取り込みと再利用条件

[English](../../en/development/buffers.md) · [目次](../index.md)

クライアントが `wl_buffer` を破棄しても、提出した処理はその画素を読んでいるかもしれない。判断の基準は、**次に書き換えるメモリを誰がまだ読めるか**。

| 領域 | 利用終了の条件 |
|---|---|
| クライアントの SHM・単色画素 | 必要な画素をコピー済み。別の確定待ちの利用も確認する。 |
| クライアントの DMA-BUF | 対象を保持する Surface や処理がなく、全出力と取得を含む最終 GPU 利用が完了した。 |
| Renderer の転送元・Texture・命令 | 未提出で参照を失ったか、提出先の Fence が完了した。 |
| [表示用バッファ](outputs.md) | GPU と KMS の両方が利用を終えた。 |

[`get_release`](../api/wayland.md) と明示同期の release は commit 単位。同期した子の更新が親への適用前に置換された場合も解放する。commit 前に Surface が消えた場合は未確定の要求を通知しない。暗黙同期の `wl_buffer.release` はバッファ単位で、別名で同じメモリを渡した場合は各利用の終了を待つ。

## SHM の部分更新

[WL](../../../crates/axial-wl/src/wayland/shm.rs) は形式・寸法・stride・offset と実際の範囲を確かめ、Runtime が [Renderer の転送領域](../../../crates/axial-renderer/src/resource.rs)へ読み出しをつなぐ。同じ ID の再 attach でも新しい内容として読む。attach なしなら現状を維持し、NULL なら画像を除く。

同じ GPU・形式・寸法で変更範囲が分かり、単独所有のときだけ Image を上書きできる。終了アニメーションが古い画像を保持していれば、新しい画像を全面初期化する。最初の描画と同じ提出で転送するため、描画前に置換された画像の転送を省ける。

未提出の変更があれば、一つの既存矩形に収まる更新は読み取り成功後に該当行を置き換える。離れた矩形は容量内で追記し、それ以外は別領域にまとめて成功後に交換する。途中の読み取り失敗で確定済みの画素や世代を変えない。

## DMA-BUF の待機と所有権

通知した形式と modifier の組、Plane と寸法を検証し、複製した FD から Vulkan に取り込めて初めて成功を返す。再 attach で Image は共有できるが、前回の読み取り可能判定は引き継がない。

- **暗黙同期**　提出直前に待ち時間 0 の poll で、読み取りは `POLLIN`、取得先への書き込みは `POLLOUT` を確認する。未完了なら sync file を一時的な Vulkan Semaphore に取り込んで GPU で待つ。
- **[明示同期](../../../crates/axial-wl/src/wayland/syncobj.rs)**　Render Node で Timeline の取込・通知・Signal を確認して公開する。commit ごとの acquire を即時確認し、未提出・未完了なら eventfd で該当する Smithay の処理だけを再開する。読み取らず捨てた更新は acquire 前でも解放できる。

明示同期に暗黙の待機を重ねない。どちらでも Vulkan のメモリ依存と外部所有権の移譲は必要で、サンプリングの前後に FOREIGN から取得し FOREIGN に返す。

## 完了と予算

[Fence 待機スレッド](../../../crates/axial-renderer/src/completion.rs)は結果を渡してから eventfd でイベントループを起こす。回収・解放は描画側だけが行う。タイムアウトは完了として扱わない。

Renderer の割り当ては予備の転送領域も含め合計 1 GiB、外部画像の取込は別枠で Vulkan の各ヒープの半分まで。両方に単一割り当てサイズと割り当て総数の制限がかかる。
