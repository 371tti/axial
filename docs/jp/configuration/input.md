# キーボード、ショートカット、Seat

[English](../../en/configuration/input.md) · [目次](../index.md)

## キーボード

[設定画面](settings.md)の **Keyboard → Choose** で XKB の名前やコードを検索し、**↑ / ↓** と **Enter** で選びます。米国配列なら **Layout** を `us`、**Model** を `pc105` にします。リピートを止めるには **Repeat rate** を 0 にします。[日本語入力と IME](../integrations/desktop.md)は別に設定します。

複数配列は位置で対応させます。`layout: "us,jp"` と `variant: ",kana"` なら米国は標準、日本語はかなです。画面で配列を変更すると、その位置のバリアントだけが標準に戻ります。**Options** は選択でオン／オフを切り替え、排他的な組では最後の選択を使います。

## キーを変更する

**Shortcuts** または **Applications** の **Record** を押し、同時に使うキーを押します。最初のキーを離すと記録が終わります。修飾キーだけを指定する欄では修飾キーだけを押して離します。**Esc** 単独、フォーカス移動、別の場所のクリック、10 秒経過で中止します。鉛筆アイコンで手入力もできます。

次の例は方向を J / L / I / K に変え、境界までの移動と Swap の修飾キーを入れ替えます。マウス移動にも使う `pan`、`carry`、`resize` はそのままです。

```yaml
shortcuts:
  left: J
  right: L
  up: I
  down: K
  pan_boundary: Mod+Ctrl+Shift
  swap: Mod+Shift
```

競合すると元の設定が残り、理由が行内に出ます。例えば左を `H` にすると `Mod+H` が最小化と重なるため、同時に `minimize` も変更します。Mod 自体を `Home` にすると `Home+Enter` と `Mod+Enter` が重なります。[端末の割り当て](programs.md)も確認してください。

[既定の操作](../reference/keys.md) · [キーの書式と制約](../reference/config.md#shortcuts)

## アプリへの許可

`xdg-desktop-portal` を導入し、`axial-session` または `./run.sh` で起動します。`AXIAL_PORTAL=0` では利用できません。ポータルが識別できるアプリから GlobalShortcuts の登録を要求します。

1. アプリ ID と操作を確認し、提示されたキーを使うか **Record** で変更します。
2. **Allow on** で操作ごとに Seat を選びます。**Virtual** は仮想、**Offline** は現在未接続です。同じキーでも Seat が重ならなければ別のアプリ操作に割り当てられます。RD は接続ごとに別名、MCP は同じ入力名で再接続すると許可を再利用します。
3. **Allow selected** で許可します。初回の **Deny all** は全件を断ります。保存後にキーとボタンを離すと、他のウィンドウにフォーカス中でも通知が届きます。ロック中やショートカット抑止中は発火しません。

アプリ終了後も **Shortcuts → Global shortcuts → Edit** で変更できます。**Save** で保存し、**Revoke → Revoke shortcut** で許可を取り消します。

## 機器の共有

**Input seats** でキーボード 1 台とマウス 2 台を分ける例です。

1. **Add seat** で `Guest` を追加します。**Device assignments** で各マウスは片方の Seat、キーボードは両方を選びます。未指定の機器は先頭の Seat が受け取ります。
2. 各マウスで別々の入力欄をクリックします。共有キーボードは最後にキーかボタンを押した割り当て先 1 つに入力します。移動やスクロールでは切り替わりません。ドラッグと同時押しは開始した Seat に届き続けます。
3. **Mod + F6** を押して離すと、割り当て順に次の Seat が最後にフォーカスしたウィンドウへ入力できます。

![共有キーボードと専用マウス](../../assets/screenshots/seats.png)

**Refresh** で再検出し、**Show all & paths** でパスを確認します。`by-path` の機器は同じポートへ戻します。未接続でも割り当ては残ります。YAML では共有するパスを各 Seat に書きます。次の例では主 Seat のマウスは未指定です。

```yaml
physical_seats:
  - name: seat0
    devices: [/dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd]
  - name: Guest
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:3:1.0-event-mouse
```

## 予備枠

起動後に追加する物理 Seat と操作用の RD・MCP 接続は、**Spare seats** の枠を一つずつ使います。閲覧だけなら消費しません。不足時は現在の割り当てと接続を維持し、再起動待ちになります。予備数とアプリに公開する `wl_seat.name` の変更には Axial の再起動が必要です。
