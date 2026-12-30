# Axial の API と安定性

[English](../en/api.md) · [目次](../README.md)

スクリプトから操作するなら [Control API](api/control.md)、AI に操作を任せるなら [MCP](axial-mcp.md)、アプリや Shell の統合には [Wayland](wayland-api.md) を使います。複数の Viewport が同じ World を映し、入力とフォーカスは Seat ごとに独立します。

## 公開範囲

| 安定性 | 対象 | 更新時の扱い |
|---|---|---|
| **Stable** | [Control v1](api/control.md) の接続、Seat・Viewport 管理、一覧、入力、カメラ、静止画取得 | 同じ API 番号で文書化した要求・応答と意味を維持 |
| **Experimental** | [axial greeter](guide/greeter.md)、[Control の拡張](api/control.md#experimental)、[MCP のツール](axial-mcp.md)、[カスタムシェーダーの入出力](guide/settings.md#枠とグリッドのシェーダー) | 公開しているが 0.x の更新で変更・削除できる。対象バージョンの仕様を確認 |
| **Internal** | パネルの IPC、MCP の許可 FD、[RD の通信形式](remote-desktop.md)、Rust の各 crate、[テスト用 Python API](guide/testing.md#ケースを追加する) | 同じリビジョンで利用する。外部からの互換性は保証しない |

[WMC の構文](wmc.md)や [CLI・設定](guide/settings.md)は利用者向けのリファレンスに従います。`wmc` 経由で実行できるコマンドは Control の拡張です。Wayland の対応バージョンは接続ごとの `wl_registry`、MCP のツールは `tools/list` で確認します。RD の ALPN は専用クライアントとサーバーの通信形式を識別します。

## バージョンの判断

- `axial --version` は製品のバージョンです。制御ソケットで `api` を送ると `OK 1` が返ります。`ERR` や知らない番号を受けたら、操作を送る前に停止してください。
- Stable には新しい要求や JSON のフィールドを追加できます。クライアントは未知のフィールドを無視し、エラー文や JSON キーの順序に依存しないでください。
- 必須引数の追加、フィールドの削除・型変更、座標系・単位・権限・寿命の変更など、既存の操作を壊す変更では API 番号を上げ、移行方法を記載します。旧版の並行提供は保証しません。
- 新しい独自機能は原則 Experimental とします。利用条件、入出力、失敗時の挙動を明文化し、実際のクライアントで必要な互換性をテストしてから Stable に移します。
