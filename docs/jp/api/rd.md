# RD の接続と通信形式

[目次](../index.md)

RD の通信形式は **Internal** です。専用クライアントとサーバーは同じリビジョンに揃えます。以下は ALPN `axial-rd/7` の実装です。外部クライアント向けの互換性や旧版への切り替えは保証しません。[接続・画質の設定](../integrations/rd.md)で利用方法を確認できます。

## 接続と認証

UDP（既定 4433）上の QUIC で TLS 名 `axial.invalid` を使います。初回はサーバーの公開鍵（SPKI）の SHA-256 を照合し、以後はホスト・ポートごとに記録した鍵と一致する場合だけログインします。

制御はクライアントから開く双方向ストリーム 1 本です。各メッセージはビッグエンディアンの `u16` バイト長と、その長さの postcard データです。余分なデータは拒否されます。[型定義](../../../crates/axial-rd/src/protocol.rs)の順序も通信形式の一部です。

1. 接続後 90 秒以内にストリームを開き、受理後 10 秒以内に `Login { user, password }` を送ります。名前は ASCII 英数字・`-`・`_` で 1〜32 文字、パスワードは 1〜1024 バイトです。サーバーは Argon2id で照合します。
2. `Views` で公開中の画面名を受け、60 秒以内に `Option<Open>` を送ります。`None` なら一覧の取得で終了します。`Some` は `target`（`Create { width, height }` または `Share(name)`）、`view_only`、任意の `bitrate`・`fps`・`max_q_index` を含みます。
3. `Opened` は確定した `name`、`width`、`height` と映像設定 3 項目を返します。通常は操作に予備 Seat が一つ必要です。閲覧専用は Seat を使いません。[ログイン画面](../integrations/greeter.md)では既存の 1 画面に 1 接続だけ許可します。

例として `axial-rd-client alice@192.168.1.10 --viewport DP-5-Viewport --view-only` は `Share("DP-5-Viewport")` と `view_only=true` を送り、映像設定をサーバーに委ねます。

## 映像

AV1 で新しく画面を作るときは、幅と高さを正の偶数にし、幅を 4096 以下にします。`ceil(幅/64) × ceil(高さ/64) ≤ 2304` も満たしてください。既存画面でも NV12 には偶数の寸法が必要です。さらに両端の GPU が対応する必要があります。

[映像データグラム](../../../crates/axial-rd/src/protocol/video.rs)は 16 バイトのヘッダーと AV1 断片です。先頭からフレーム ID（u64）、全長（u32、最大 15 MiB）、断片の基準長（u16）、0 始まりの番号（u16）をビッグエンディアンで格納します。受信側は最新の未完成フレーム一つだけを保持します。

差分の参照先はキーフレームだけです。復号したら `KeyReady(id)` を返します。サーバーは確認まで次の映像に進みません。`Refresh(last)` で受信済み ID より新しい映像を再要求できます。

## 入力と終了

- `Motion` は相対移動、`Key` と `Button` は evdev コードと押下状態、`Wheel` は整数の刻み、`Text` は確定文字列です。[Control](control.md) の入力制約に従います。`Ping(token)` に対する `Pong(token)` で先行入力の処理を確認できます。アプリの再描画は別途確認します。
- `BeginViewport` / `BeginWindow` では映像の左上を基準に開始点を指定します。`Transform` に開始からの総変位と倍率（Window は 1）、`ResizeWindow` に総変位を送り、`EndGesture` で終了します。`Home` はカメラを原点・等倍に戻します。
- `TextRejected` と `GestureRejected` は接続を保ったまま返ります。認証・画面選択・映像の失敗は `Error` または切断、閲覧専用からの入力や不正な順序は切断の原因になります。`Close` または切断で押下と Seat、取得接続を解放します。一時画面は最後の利用後に消えます。
