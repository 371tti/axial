# 操作動画の収録

リポジトリのルートから実行します。`axial`、`axial-ui`、`axial-mcp` を同じディレクトリに置きます。Linux 上で Vulkan、Python 3（PyGObject、PangoCairo、pycairo）、FFmpeg（libx264、libwebp、libwebp_anim）、swaybg、rsvg-convert、D-Bus、Chromium、Alacritty、Vim、Nautilus、btop、util-linux の `script`、Adwaita フォントを使用します。

```sh
bin=/usr/bin/axial
out=$(mktemp -d /mnt/ramdisk/axial-video.XXXXXX)
tools/record/record.sh "$bin" "$out" all
tools/record/record.sh "$bin" "$out" demo
tools/record/record.sh "$bin" "$out" mcp
tools/record/finish.sh "$out"
```

- 第 4 引数で GPU を指定できます（例 `/dev/dri/renderD129`）。一時ファイルは出力先に作ります。最長のテイクは圧縮前に約 22 GB を使います。
- `all` は操作別の 24 本です。`keys`、`visible`、`mouse`、`state`、`wmc` で一部だけ撮り直せます。`demo` はトップ用の 43 秒です。7 枚の窓を使い、マウス移動、Swap、四方向のフォーカス移動、WMC での 3 分割、別の場所での履歴の再実行までを通して収録します。
- `mcp` は 2 プロセスで [Iris](iris.py) と [Atlas](atlas.py) を操作します。担当者が個別に接続する場合は `live` を使い、表示されるコマンドをそれぞれ実行します。両者が接続すると録画が始まります。2 つのカーソル移動が時間的に重なったことを確認し、保存した設定と端末の出力を照合します。
- `finish.sh` は操作別動画のうち 11 本を再圧縮せずにつなぎ、47 秒のガイドを作ります。README 用のアニメーション WebP と MCP の GIF、MCP の静止画、各動画の再生前に表示する WebP も生成します。撮り直した場合は対応する `posters/` の画像も更新します。

各回で専用の HOME、D-Bus セッション、headless Axial を起動します。[操作の台本](controls.py)では収録前に WMC で窓を配置し、収録中はキーとマウスの入力を送ります。MCP の 2 つの Viewport は同じ領域を映します。録画はどちらも `seat0` の出力に操作名とキーを重ねた 1920 × 1080、60 fps の映像です。

ログの `repeated` は取得が遅れて前のフレームで補った回数です。動画で入力と表示、WMC の補完先、両 Seat の同時操作を確認し、採用するファイルを [docs/assets](../../docs/assets/) にコピーします。
