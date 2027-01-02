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

**最初に `[Session]` の `build=` と終了理由を確認します。** 冒頭の `Axial report` はレポートを作った版です。更新を挟むと、障害が起きた版と異なることがあります。

- `[session-error]` はセッションの失敗理由、`[panic]` は Rust の panic とバックトレースです。正常終了後も前の記録が残ります。末尾の `Z` は UTC です。
- `[Environment]` はそのセッションの環境、`[Startup]` は使用した GPU や画面モード、`[Current environment]` はレポート作成時の環境です。`see` と `same as` は、同じ内容がある参照先を示します。

保存先は `${XDG_STATE_HOME:-$HOME/.local/state}/axial/` です。物理画面では今回と前回、ヘッドレスでは直近のセッションを残し、それぞれ最新の panic とセッションエラーを別に保持します。

## 出力例

### 起動したアプリが異常終了した場合

この PC で保存先を分け、`axial --headless 1920x1080 --hz 165 -- /usr/bin/false` を実行した後の `axial report` の全文です。`/usr/bin/false` は必ず終了コード 1 を返します。`startup client exited with exit status: 1` が終了理由です。この例では Axial の panic は発生していません。

この例では GPU が 2 台あります。`[Environment]` の `DRM card1` と `DRM card2` は検出した機器で、描画に使ったのは `[Startup]` の `Vulkan` 行にある RTX 4070 SUPER です。`backend=headless` なので、`165000 mHz` は仮想出力の 165 Hz を示します。

<details class="custom-block details">
<summary>アプリ異常終了時のログ全文</summary>

```log
Axial report 0.3.0 build=961333b58522 generated=2027-01-02T05:16:50.913Z

--- last-headless-session-error.log ---
[Environment]
OS: CachyOS
Kernel: Linux 7.3.9-1-cachyos x86_64
CPU: Intel(R) Core(TM) Ultra 9 285K
Available logical CPUs: 24
RAM: 65074204 kB
XDG session type: wayland
NVIDIA kernel module: 620.85.02
DRM card1: PCI 8086:7D67 driver i915
DRM card2: PCI 10DE:2783 driver nvidia
[Startup]
Xwayland=false RD=false MCP=true capture=true screencopy=false physical_seats=1 agents=0 shaders=2 stats=false stats_csv=false scheduling=Immediate margin_us=100
Vulkan: NVIDIA GeForce RTX 4070 SUPER PCI 10de:2783 API 1.4.357 driver=NVIDIA 620.85.02 (0x9b154080) render=Some((226, 129))
Output 0: 1920x1080 165000 mHz transform=Normal
[Session] axial 0.3.0 build=961333b58522 pid=2194044 started=2027-01-02T05:16:50.692Z backend=headless debug_assertions=true
[session-error] 2027-01-02T05:16:50.902Z thread=main
Available RAM: 27715780 kB
Free swap: 52908980 kB
Load (1/5/15 min): 0.05 0.03 0.02
Process RSS: 175236 kB (peak 175236 kB)
Threads: 8
Open file descriptors: 80
event handler at src/runtime.rs:452:35: startup client exited with exit status: 1

--- last-headless.log ---
[Environment] see last-headless-session-error.log
[Startup] see last-headless-session-error.log
[Session] see last-headless-session-error.log

[Current environment] same as last-headless-session-error.log
```

</details>

### 記録がない場合

同じ PC で普段の保存先を使ったときの全文です。`No saved Axial diagnostics.` と出た場合は、現在の環境だけが分かります。**過去に異常終了したかどうかは判断できません。** [システムの記録を確認します](problems.md#終了したのにログがない)。

<details class="custom-block details">
<summary>記録がない場合のログ全文</summary>

```log
Axial report 0.3.0 build=961333b58522 generated=2027-01-02T05:16:31.981Z
No saved Axial diagnostics.

[Current environment]
OS: CachyOS
Kernel: Linux 7.3.9-1-cachyos x86_64
CPU: Intel(R) Core(TM) Ultra 9 285K
Available logical CPUs: 24
RAM: 65074204 kB
XDG session type: wayland
NVIDIA kernel module: 620.85.02
DRM card1: PCI 8086:7D67 driver i915
DRM card2: PCI 10DE:2783 driver nvidia

```

</details>

[症状から調べる](problems.md) · [既知の課題](../../../todo.md)
