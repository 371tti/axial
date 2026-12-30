# 自動テストと実機確認

[English](../../en/development/testing.md) · [目次](../index.md)

[ビルド環境](contributing.md)に rustfmt と Clippy を用意し、リポジトリのルートで実行します。GPU テストとケースには Vulkan 対応 GPU、ケースには PyYAML（Arch の `python-yaml`）も必要です。

## 検証を選ぶ

```sh
./test.sh basic
./test.sh basic --gpu
./test.sh case --list
./test.sh case explicit-sync shm-damage
./test.sh case --failed
```

`basic` は Python の集計テスト、整形、Clippy、ワークスペースのテストを実行します。`--gpu` でオフスクリーン描画、Runtime、描画の再生、Control の検証を追加します。`case` は名前を省くと全件です。`all` は `basic --gpu`、`case`、[性能測定](performance.md)を順に行います。いずれも実画面は切り替えません。

| 変更箇所 | [ケース](../../../tests/cases/)の例 | 確認点 |
|---|---|---|
| バッファと同期 | `explicit-sync`、`shm-damage`、`shm-reveal` | 複数出力・再利用時の早すぎる Release、再表示時の欠け |
| 入力と UI | `seat-isolation`、`owned-layer`、`wmc`、`live-config` | 他 Seat への入力漏れ、設定反映失敗時の状態 |
| 外部連携 | `mcp-session`、`mcp-share`、`mcp-text`、`xwayland`、`global-shortcuts` | 権限、切断後の解放、文字配送とクリップボードの分離 |

`target/verification/<分類>/report.json` は毎回置き換わります。同じ階層の `<名前>/run.log` を確認し、`case --failed` で前回の失敗分を再実行します。`FAIL`・`ERROR`・`TIMEOUT` は非ゼロ終了です。`SKIP` は未検証です。たとえば GPU が `linux-drm-syncobj-v1` を公開しない場合は `explicit-sync` を検証できません。

## テスト API

[seat-isolation](../../../tests/cases/seat-isolation/test.py) を縮めた例です。`tests/cases/shared-camera/session.yaml` に環境を書きます。必須は `headless`、任意で `seats`、`hz`、`gpu`、`timeout`（秒、既定 30）、`env`（文字列の組）を指定します。

```yaml
headless: 640x384
seats: [alice, bob]
timeout: 15
```

同じ場所の `test.py` に判定を書き、`./test.sh case shared-camera` で実行します。ポインターまで共有してしまう不具合と、ズームが共有されない不具合の両方を検出します。

```python
def test(axial):
    alice, bob = axial.seat("alice"), axial.seat("bob")
    alice.command("move 42 64")
    bob.command("attach alice")
    bob.command("move 200 100")
    bob.command("zoom 0.5")
    assert alice.info().zoom == 0.5
    assert alice.info().pointer == (42, 64)
    assert bob.info().pointer == (200, 100)
```

[テスト API](../../../tools/headless.py) は一時 HOME と専用 Wayland ソケットを使い、実行ユーザーの権限で動きます。信頼できるケースだけを実行します。`test(axial)` はアサーションで判定し、戻り値は `None` です。

- 同じ場所の `config.yaml` を `axial.config` にコピーします。省略時は `ime: inherit`。`axial.launch(...)` でアプリを起動し、`axial.wait_until(lambda: ...)` で条件成立を待ちます。
- `axial.seat(name)` は [Control](../api/control.md) に接続します。主画面に入力する場合は `seats` に `seat0` を追加します。追加 Seat の `windows()`、`viewports()`、`wmc(command)` は JSON をデコードして返します。`capture()` は `width`、`height`、`frame_id`、BGRA8 の `pixels` を返します。

手動で同じ操作を試すには GTK 4.8 以降と PyGObject を用意し、Axial 内で `python3 tools/viewport.py --claim alice` を実行します。**Create** で画面を作り、**Select** で確認し、**Attach** で操作します。別の端末から `--claim bob` で同じ画面に接続できます。両方を **Detach** してから **Destroy** で削除します。

## GPU と物理画面

まず `--list-gpus` で実機のカードと端子を選びます。`--probe` は表示を切り替えず、GBM バッファ 2 枚への描画・読み戻しと DRM 登録情報を照合します。別 GPU を試すには `--gpu /dev/dri/renderD128` を追加し、ログで `DRM PRIME` か `GPU copy` かを確認します。

```sh
target/debug/axial --list-gpus
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
```

Atomic Commit、PageFlip と実表示は別 TTY へ一般ユーザーでログインして確認します。次は 120 秒で終了します。途中終了は **Ctrl + Alt + Esc**。ログを取る短い試験には `./test.sh display DP-5 60 30` も使えます。

```sh
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

- 端末を 2 枚開き、[Swap](../controls/swap.md) の往復、ズーム、連続リサイズ後の表示とクリック位置を照合します。アニメーションの有無で最終矩形が変わらず、古い画素や Vulkan 検証エラーが残らないことを確認します。
- [複数出力](../configuration/displays.md)では異なる Hz で片方に動画、他方で入力を試します。配置変更の取り消し・確定、端子の抜き差し、VT 復帰の後に表示・入力・ポインターの境界を確認します。
- [画面ロック](../integrations/sharing.md)で物理画面の配信が止まり、独立画面の接続が続くことを確認します。[RD](../integrations/rd.md) は対象機で映像と入力を試し、切断後に押下が解除され予備 Seat を再利用できることを確認します。
