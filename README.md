<p align="center">
  <img src="images/axial-banner.svg" width="720" alt="Axial">
  <br>
  <img src="images/axial-description.svg" width="720" alt="A Wayland compositor for Linux with an infinite desktop you can pan and zoom.">
</p>

[日本語の目次](docs/jp/index.md) · [English documentation](docs/en/index.md) · [操作動画 / Controls (47 s)](docs/assets/axial-controls.mp4)

Axial は Linux 向けの Vulkan ベースの Wayland コンポジターです。一枚の平面にウィンドウを並べ、カメラを動かして作業場所を切り替えます。[複数のカメラと入力](docs/jp/concepts/world.md)を使えば、手元の画面を動かさずに [別の端末](docs/jp/integrations/rd.md)や [AI](docs/jp/integrations/mcp.md) から同じデスクトップを操作できます。

## 始める

[インストールと初回ログイン](docs/jp/getting-started/install.md) → [移動とズーム](docs/jp/controls/windows.md) → [設定](docs/jp/configuration/settings.md) · [キー早見表](docs/jp/reference/keys.md)

Arch Linux / CachyOS では [リリース版](https://github.com/371tti/axial/releases/latest)のインストーラーで [DMS](docs/jp/integrations/desktop.md) も選べます。複数 GPU からの同時出力は実機未確認です。

[AUR の axial-git](https://aur.archlinux.org/packages/axial-git) は `paru -S axial-git` で導入できます。登録は [@akku1139](https://github.com/akku1139) さん。PKGBUILD の更新が追いついていない場合はリリース版を使ってください。

[![Axial の操作デモ。Swap、ズーム、グリッド移動、WMC の move と call（18秒）](docs/assets/axial-demo.gif)](docs/assets/axial-demo.mp4)

[![Axial MCP のデモ。Iris が設定を変更し、Atlas が端末で確認する（12秒）](docs/assets/axial-mcp.gif)](docs/assets/axial-mcp.mp4)
