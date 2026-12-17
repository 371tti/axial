# Axial

無限(?)の2次元空間にwindowをならべて、カメラを自由に移動させるかんじの Vulkan ベースの Wayland コンポジタです。

複数の viewport, seat に対応します。またNVIDIA GPU環境で開発してるのでNVIDIA民への希望があります。

実ディスプレイへの表示は viewport を display へバインドするようなものです。ほかにもencoderにバインドしてRemote Desktopしたりして遊べます。

これは AI Agent による computer use や自動検証で便利だとおもいます。そうでしょう？

Axial is a Vulkan-based Wayland compositor. Put windows anywhere in an infinite(?) 2D space and move the camera around. Give a monitor its own view, stream another over remote desktop, or let an AI agent take a seat. Handy for automated testing, right?

| | 日本語 | English |
|---|---|---|
| Axial | [利用ガイド](docs/jp/guide.md) | [User guide](docs/en/guide.md) |
| RD | [リモートデスクトップ](docs/jp/guide/remote-desktop.md) | [Remote desktop](docs/en/guide/remote-desktop.md) |
| Design | [設計仕様](docs/jp/architecture.md) | [Architecture](docs/en/architecture.md) |
| Wayland | [API 対応表](docs/jp/wayland-api.md) | [Protocol support](docs/en/wayland-api.md) |

[config.yaml](config.yaml) · [wmc.yaml](wmc.yaml) · [rd.yaml](rd.yaml) · [TODO](todo.md) · [Docs](docs/README.md)
