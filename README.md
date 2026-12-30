<p align="center">
  <img src="images/axial-banner.svg" width="720" alt="Axial">
  <br>
  <img src="images/axial-description.svg" width="720" alt="A Wayland compositor for Linux with an infinite desktop you can pan and zoom.">
</p>

> [!NOTE]
> 複数の GPU を使う構成は実機未確認です。

二次元のgrid空間に自由にウィンドウを並べて、カメラを動かして使う Linux 向けの Vulkan ベースの Wayland コンポジタです。

remote desktop、headless, computer use MCP, vulkan renderer, custom shader を提供し、viewport と seat を土台にしたスケーラブルで美しい設計です。(たぶん)

Quickshell ベースの **Dux Modular Shell（DMS）** と一緒にインストールできます。

**[AUR](https://aur.archlinux.org/packages/axial-git)**（@akku1139 さんが登録してくれました！PKGBUILDの更新がされていない場合はreleaseのスクリプトを利用してください。）

```sh
paru -S axial-git
```

先に `rustup install stable` の実行が必要かもしれません。

<br>

<p align="center">
  <a href="docs/README.md">ドキュメント / Documentation</a>
  ·
  <a href="docs/assets/axial-controls.mp4">操作ガイド / Window controls (47s)</a>
</p>

[![Axial の操作デモ。マウスでの移動、Swap、Mod + Ctrl + Alt + 矢印で上下左右の窓を選択、WMC の履歴から別の場所に配置を復元（43秒）](docs/assets/axial-demo.webp)](https://371tti.github.io/axial/)

[![Axial MCP のデモ。Iris が設定を変更し、Atlas が端末で確認する（12秒）](docs/assets/axial-mcp.gif)](docs/assets/axial-mcp.mp4)
