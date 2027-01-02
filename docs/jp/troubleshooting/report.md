# 不具合報告と診断ログ

[GitHub の不具合報告フォーム](https://github.com/371tti/axial/issues/new?template=bug_report.yml)に、起きたことを自由にお書きください。日本語で報告できます。診断ログの添付は任意です。

## 診断ログを添付する

1. `axial report` で内容を確認します。ログイン画面に戻った場合は再ログイン後に、Axial が起動しない場合は同じユーザーで TTY から実行できます。
2. 次のコマンドで本人だけが読めるファイルを作ります。既存のファイルは上書きしません。

   ```sh
   axial report -o axial-report.txt
   ```

3. **保存したファイルを開き、パス、エラー文、バックトレースに個人情報や秘密情報が残っていないか確認してください。** ホームのパスは `$HOME` に置き換わります。公開できない箇所を除き、本文にファイルを添付するか、該当部分を貼り付けます。自動送信はありません。

SDDM のセッションログには他のアプリの出力も混ざります。ログ全体の公開は避けてください。

## 発生時の記録を探す

ヘッドレスで起動したクライアントが終了コード 1 を返したときの抜粋です。

```text
--- last-headless-session-error.log ---
[Startup]
Output 0: 1920x1080 165000 mHz transform=Normal
[session-error] 2027-01-02T03:46:13.692Z thread=main
Threads: 8
Open file descriptors: 80
event handler at src/runtime.rs:452:35: startup client exited with exit status: 1
```

- `[Session]` の `build=` は障害が起きたときの Axial の識別子です。冒頭の `Axial report` と `axial --version` には、現在の実行ファイルの識別子が出ます。
- `[session-error]` にはセッションの失敗理由、`[panic]` には Rust の panic とバックトレースが残ります。正常終了後も前の記録が残るため、発生時刻と照合してください。末尾の `Z` は UTC です。
- `[Environment]` は記録したセッションの OS、カーネル、CPU、メモリ、GPU などです。`[Startup]` には Vulkan ドライバーや画面モード、`[Session]` には直近のイベントが入ります。`[Current environment]` はレポート作成時の環境です。同じ内容は参照先だけを表示します。

保存先は `${XDG_STATE_HOME:-$HOME/.local/state}/axial/` です。物理画面では今回と前回、ヘッドレスでは直近のセッションを残し、それぞれ最新の panic とセッションエラーを別に保持します。

[記録が残っていないとき](problems.md#突然終了した) · [既知の課題](../../../todo.md)
