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

![設定画面と端末を Swap で入れ替え、WMC の move で移動。グリッドを見渡してカーソルの見本を拡大し、call で元の2枚を呼び寄せる様子](docs/assets/axial-demo.gif)

**Super** を押しながらホイールでズーム、マウスで移動。キーを離すとその場所で等倍に戻ります。コマンドパレット（WMC）の `move` でウィンドウのある場所へ移動し、`call` でほかのウィンドウを手元に呼び寄せます。

[紹介動画 / Demo · 18s](docs/assets/axial-demo.mp4) · [操作ガイド / Window controls · 47s](docs/assets/axial-controls.mp4)

### Axial MCP

![2つの MCP 接続で、左の Iris がアニメーションの長さを変更し、右の Atlas が端末で設定ファイルを確認する様子](docs/assets/axial-mcp.gif)

同じデスクトップを別々のカーソルとキーボードで操作できます。**Iris** がアニメーションの長さを 425 ms から 1,000 ms に変え、**Atlas** が端末で `config.yaml` を読み直します。

[MCP デモ / MCP demo · 12s](docs/assets/axial-mcp.mp4) · [使い方](docs/jp/guide/viewport.md#axial-mcp) · [Setup](docs/en/guide/viewport.md#axial-mcp)

<details>
<summary>スクリーンショット / Screenshots</summary>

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

</details>
