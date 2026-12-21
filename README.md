<p align="center">
  <img src="images/axial-banner.svg" width="720" alt="Axial">
  <br>
  <img src="images/axial-description.svg" width="720" alt="A Wayland compositor for Linux with an infinite desktop you can pan and zoom.">
</p>

> [!WARNING]
> **v0.2.0 の GPU 互換性**
>
> - **Mesa** の Vulkan ドライバーを使った物理画面への出力はサポート対象外です。Axial が起動しない、または画面が表示されない場合があります。
> - **複数の GPU にまたがる同時出力**には対応していません。複数のモニターを使う場合は、すべて同じ GPU（同一 DRM カード）に接続してください。

二次元のgrid空間に自由にウィンドウを並べて、カメラを動かして使う Linux 向けの Vulkan ベースの Wayland コンポジタです。

remote desktop、headless, computer use MCP, vulkan renderer, custom shader を提供し、viewport と seat を土台にしたスケーラブルで美しい設計です。(たぶん)

Quickshell ベースの **Dux Modular Shell（DMS）** と一緒にインストールできます。

<br>

<p align="center">
  <a href="docs/README.md">ドキュメント / Documentation</a>
  ·
  <a href="docs/assets/axial-controls.mp4">操作ガイド / Window controls (47s)</a>
</p>

[![Axial の操作デモ。Swap、ズーム、グリッド移動、WMC の move と call（18秒）](docs/assets/axial-demo.gif)](docs/assets/axial-demo.mp4)

[![Axial MCP のデモ。Iris が設定を変更し、Atlas が端末で確認する（12秒）](docs/assets/axial-mcp.gif)](docs/assets/axial-mcp.mp4)
