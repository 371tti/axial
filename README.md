<p align="center">
  <img src="images/axial-banner.svg" width="720" alt="Axial">
  <br>
  <img src="images/axial-description.svg" width="720" alt="A Wayland compositor for Linux with an infinite desktop you can pan and zoom.">
</p>

> [!WARNING]
> **v0.2.1 の GPU 互換性**
>
> - **NVIDIA GeForce RTX 4070 SUPER** で動作確認済みです。
> - **Mesa** での画面出力は実機未確認です。対応予定ではあります。
> - **複数の GPU にまたがる同時出力**は未実装です。現在は同じ GPU に接続した複数の画面を使えます。

二次元のgrid空間に自由にウィンドウを並べて、カメラを動かして使う Linux 向けの Vulkan ベースの Wayland コンポジタです。

remote desktop、headless, computer use MCP, vulkan renderer, custom shader を提供し、viewport と seat を土台にしたスケーラブルで美しい設計です。(たぶん)

Quickshell ベースの **Dux Modular Shell（DMS）** と一緒にインストールできます。

**[AUR](https://aur.archlinux.org/packages/axial-git)**（@akku1139 さんが登録してくれました！）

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

[![Axial の操作デモ。Swap、ズーム、グリッド移動、WMC の move と call（18秒）](docs/assets/axial-demo.gif)](docs/assets/axial-demo.mp4)

[![Axial MCP のデモ。Iris が設定を変更し、Atlas が端末で確認する（12秒）](docs/assets/axial-mcp.gif)](docs/assets/axial-mcp.mp4)
