# 枠とグリッドのシェーダー

[English](../../en/configuration/shaders.md) · [目次](../index.md)

まずウィンドウ枠だけを変更します。`slangc` を Axial から実行できるようにし、信頼する Slang ファイルを用意します。Arch パッケージの例は `/usr/share/doc/axial/examples/shaders/` にあります。

1. [設定画面](settings.md)の **Graphics → Shaders → Window border** に [duotone.slang](../../../examples/shaders/duotone.slang) のパスを入力し、**Enter** で確定します。
2. 別のウィンドウを選びます。フォーカスしたウィンドウに青から紫へ変わる太い枠が残れば成功です。
3. パスを消して **Enter** を押すと **Built-in** に戻ります。

## 3 種類を組み合わせる

`config.yaml` の隣に `shaders/` を作り、使うファイルを置きます。次はフォーカス時に[光が一度流れる枠](../../../examples/shaders/sweep.slang)、[Viewport の角](../../../examples/shaders/viewport.slang)、[点のグリッド](../../../examples/shaders/grid.slang)の例です。Mod を押して縮小し、枠とグリッドを確認します。

```yaml
shaders:
  window_border: shaders/sweep.slang
  viewport_border: shaders/viewport.slang
  grid: shaders/grid.slang
```

## 編集と検証

`axial --check-config` で全ファイルのコンパイルと入出力の互換性を確認します。別ファイルなら `--config FILE` を追加します。エラーが出たら表示されたパスと `slangc` の診断を確認してください。検証には GPU を使わないため、実機のパイプライン作成は反映時に確かめます。

Slang ファイルだけの変更は監視されません。`config.yaml` を再保存するか [SIGHUP で再読み込み](settings.md)します。再読み込みの準備に失敗すると現在の描画を維持します。[Shader API と最小例](../api/shader.md)
