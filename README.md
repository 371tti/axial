<p align="center">
  <img src="images/axial-banner.svg" width="720" alt="Axial">
  <br>
  <img src="images/axial-description.svg" width="720" alt="A Wayland compositor for Linux with an infinite desktop you can pan and zoom.">
</p>

<br>

二次元のgrid空間に自由にウィンドウを並べて、カメラを動かして使う Linux 向けの Vulkan ベースの Wayland コンポジタです。

remote desktop、headless, computer use MCP, vulkan renderer, custom shader を提供し、viewport と seat を土台にしたスケーラブルで美しい設計です。(たぶん)

Quickshell ベースの **Dux Modular Shell（DMS）** と一緒にインストールできます。

<br>

<p align="center">
  <a href="docs/README.md"><strong>ドキュメント / Documentation →</strong></a>
</p>

![設定画面で動きをプレビューし、Super でグリッドを見渡してから、Swap で端末と設定画面を入れ替え、WMC の move と call で作業場所を移す様子](docs/assets/axial-demo.gif)

**WMC** の `move` でウィンドウのある場所へ移動し、`call` で手元にほかのウィンドウを呼び寄せます。 [MP4 · 14秒 · 60 fps](docs/assets/axial-demo.mp4)

[![Super を押して見渡したデスクトップ。左の設定画面は Iris、右の端末は Atlas が別々の MCP 接続から操作している](docs/assets/screenshots/overview.png)](docs/assets/screenshots/overview.png)

**Super** を押すと、ほかの Viewport の枠が見えます。左の **Design** と右の **Editor** は MCP で開いた作業画面です。[枠と同じ色のカーソル](docs/assets/screenshots/mcp-cursors.png)に、それぞれを操作する Seat の名前（Iris、Atlas）が付きます。

<table>
  <tr>
    <th width="50%">設定画面 / Settings</th>
    <th width="50%">コマンドパレット / WMC</th>
  </tr>
  <tr>
    <td>
      <a href="docs/assets/screenshots/settings.png"><img src="docs/assets/screenshots/settings.png" alt="枠の色と角の丸みをプレビューする Appearance 画面"></a>
    </td>
    <td>
      <a href="docs/assets/screenshots/command-palette.png"><img src="docs/assets/screenshots/command-palette.png" alt="Super + / で開くコマンドの補完候補"></a>
      <a href="docs/assets/screenshots/layout-preview.png"><img src="docs/assets/screenshots/layout-preview.png" alt="call で設定画面と端末を左右に並べるプレビュー"></a>
    </td>
  </tr>
</table>
