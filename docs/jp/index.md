# Axial ドキュメント

[インストール](getting-started/install.md) → [ウィンドウ操作](controls/windows.md) → [設定画面](configuration/settings.md)

既定の Mod キーは Super です。**Mod + Ctrl + Alt + 矢印** で隣の窓を選ぶと、画面外の窓までカメラが移動します。名前で探すには [Mod + M](controls/wmc.md) を使います。

[画面外の窓への移動と配置（18 秒）](../assets/axial-demo.mp4)

画面が映らない場合は[トラブルシューティング](troubleshooting/problems.md)をご覧ください。

## 基本概念と操作

- [World・Viewport・Seat の関係](concepts/world.md)
- [カメラとウィンドウの操作](controls/windows.md) · [ウィンドウの入れ替え（Swap）](controls/swap.md) · [WMC によるウィンドウの検索と配置](controls/wmc.md)

## 設定

[画面と YAML の使い分け](configuration/settings.md) · [配色・動き・配置](configuration/appearance.md) · [キーと機器](configuration/input.md) · [ディスプレイ・GPU・同期](configuration/displays.md) · [アプリとサービス](configuration/programs.md) · [シェーダー](configuration/shaders.md)

## 連携

[DMS・IME・X11](integrations/desktop.md) · [共有とロック](integrations/sharing.md) · [リモートデスクトップ](integrations/rd.md) · [ログイン画面](integrations/greeter.md) · [MCP の設定と操作権限](integrations/mcp.md)

## 早見表

[既定キー](reference/keys.md) · [WMC 構文](reference/wmc.md) · [設定キー](reference/config.md) · [CLI・環境変数・ファイル](reference/cli.md)

## 外部 API

[接続の選び方](api/overview.md) · [Control](api/control.md) · [MCP](api/mcp.md) · [Shader](api/shader.md) · [Wayland の公開版と制約](api/wayland.md) · [対応表](api/protocols.md) · [RD](api/rd.md)

## 開発

[コードマップ](development/map.md) → [設計思想](development/principles.md) → [アーキテクチャ](development/architecture.md)

- **入力と画面管理**　[WM と座標](development/wm.md) · [Wayland](development/wayland.md) · [Xwayland](development/xwayland.md)
- **描画**　[バッファ](development/buffers.md) → [スケジューラー](development/frames.md) → [差分合成](development/rendering.md) → [出力と取得](development/outputs.md)
- **開発手順**　[ビルドとリリース](development/contributing.md) · [テスト](development/testing.md) · [統計と計測](development/performance.md)
