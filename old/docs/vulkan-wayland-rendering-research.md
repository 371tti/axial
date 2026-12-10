# Vulkan / Wayland compositor 描画調査

調査日: 2026-12-06

目的: Axial で再発した左右反転のような表示を調べるため、Vulkan を使う公開 Wayland compositor の描画経路と、現在の Axial の座標変換を比較する。

## 参照リポジトリ

| プロジェクト | clone 先 / commit | ライセンス | 調査対象 |
| --- | --- | --- | --- |
| [Jay](https://github.com/mahkoh/jay) | `research/jay` / `26cca10` | GPL-3.0 | Vulkan renderer、output transform と buffer transform、transform の screenshot test |
| [Gamescope](https://github.com/ValveSoftware/gamescope) | `research/gamescope` / `4c506b0` | BSD-2-Clause | Vulkan compute compositor と scanout image への回転 |
| [swvkc](https://github.com/st3r4g/swvkc) | `research/swvkc` / `dd8d124` | MIT | Vulkan + DRM compositor の小さな実験実装、DMA-BUF と同期の注意点 |

いずれも `research/` 以下に clone し、アプリ本体の変更と区別するため Git の対象外にした。各リポジトリの実装を Axial にコピーしたものではない。

## 参考実装から分かったこと

### Jay: 出力変換と buffer sampling を別に扱う

Jay は出力上の矩形を作る `FramebufferRect` と、クライアント buffer の UV を作る `SampleRect` を分け、どちらにも8種類の transform を明示している。出力 transform は renderer の framebuffer サイズとともに渡し、surface buffer transform はサンプル座標と論理サイズに使う。Vulkan renderer は変換済みの頂点位置と UV を vertex data として描画する。

- [transform の位置・UV 対応表](https://github.com/mahkoh/jay/blob/26cca10/src/gfx_api.rs#L117-L259)
- [renderer が buffer transform をサイズに反映する箇所](https://github.com/mahkoh/jay/blob/26cca10/src/renderer/renderer_base.rs#L244-L277)
- [Vulkan renderer の描画経路](https://github.com/mahkoh/jay/blob/26cca10/src/gfx_apis/vulkan/renderer.rs#L936-L970)
- [output transform と screenshot を確認する integration test](https://github.com/mahkoh/jay/blob/26cca10/src/it/tests/t2024_04_02_output_transform.rs#L9-L26)

重要なのは、output の向きと各 Wayland surface の buffer の向きを同じ変数で処理しない点。描画先の座標変換と、入力 texture からどの texel を読むかを独立して追跡できる。

### Gamescope: 合成を論理向きで行い、最終 store だけ回す

Gamescope の Vulkan compute compositor は、論理座標のまま layer を sample・blend し、`imageStore` の出力座標だけを回転する。90/270度では dispatch の有効幅・高さを入れ替える。これにより「画面をどちら向きに読むか」と「最終画像のどこへ書くか」が分かれている。

- [出力サイズと回転座標](https://github.com/ValveSoftware/gamescope/blob/4c506b0/src/shaders/composite.h#L6-L20)
- [compute 合成と最終 imageStore](https://github.com/ValveSoftware/gamescope/blob/4c506b0/src/shaders/cs_composite_blit.comp#L22-L49)

Axial の方式は逆で、物理出力の各 pixel から論理画面上の位置を逆引きし、その位置の scene color を計算する。どちらも成立するが、forward transform と inverse transform を同じ経路に重ねないことが必要。

### swvkc: direct DRM / DMA-BUF の制約を知るための資料

swvkc は README 自身が実験段階と説明している。SHM と DMA-BUF の import、DRM scanout、explicit synchronization の調査には使えるが、完成した compositor の設計見本として扱うべきではない。特に DMA-BUF の format modifier・row pitch と同期の TODO が残っている。

- [プロジェクトの実装範囲と制限](https://github.com/st3r4g/swvkc/blob/dd8d124/README.md#current-status)
- [Vulkan/DRM buffer の設計メモ](https://github.com/st3r4g/swvkc/blob/dd8d124/NOTES.md)

## Axial の現在の描画経路

1. [`render::scene`](../src/render.rs#L8-L79) が出力 pixel 寸法、出力の論理位置、transform、デスクトップ境界、window の画素列を scene buffer に詰める。
2. [`composite.slang`](../shaders/composite.slang#L4-L25) が compute invocation の pixel を `logical_pixel()` で論理出力座標に変換し、出力位置と workspace viewport を足して window を sample する。
3. shader は BGRA の packed pixel を storage buffer に書く。[`src/vulkan.rs`](../src/vulkan.rs#L657-L717) は compute 後に buffer barrier を置き、同じ幅・高さで swapchain image に buffer-to-image copy を行う。
4. [`create_output`](../src/vulkan.rs#L270-L397) は Vulkan display plane surface と swapchain を出力ごとに作る。

このため、反転が出た時は「client buffer の読み出し」「論理 scene と物理出力の対応」「swapchain/presentation transform」の3境界で表示パターンを観測すると切り分けやすい。

## コードを読んで見つけた確認点

### 1. 通常の4方向回転は Smithay の逆変換と整合している

[`logical_pixel()`](../shaders/composite.slang#L4-L17) の 0/90/180/270 度は、Smithay の `Transform::transform_point_in()` が定義する論理点→物理点変換を逆にたどる式になっている。pixel center を使うと `-1` の項が入り、現状の式と一致する。したがって、通常回転の式全体を根拠なく反転するのは避ける。

ただし、静的な式の確認だけでは TTY3 で再現した状態の原因は確定できない。実際の出力 transform、swapchain extent、surface transform の値が必要。

### 2. mirror + 90/270 度の2分岐は enum と式の対応が逆に見える

`transform_id()` は Smithay の `Flipped90` を 5、`Flipped270` を 7 にしている。一方、shader の case 5 は Smithay の `Flipped270` に対応する逆写像、case 7 は `Flipped90` に対応する逆写像になっている。

この不一致はコード上の指摘だが、現状 [`output_layout()`](../src/backend/drm.rs#L108-L135) が受け付ける値は 0/90/180/270 のみで、出力設定から mirror transform を指定できない。今回の左右反転が通常設定で起きる原因と断定はできない。

### 3. Wayland surface の `buffer_transform` を取得・適用していない

`App::commit()` は `SurfaceAttributes` から `buffer` と `buffer_scale` のみを取り出し、[`ShmImage`](../src/state.rs#L556-L614) に pixel bytes を保存する。shader の [`sample_window()`](../shaders/composite.slang#L44-L53) は画像を stride で読むが、surface の `buffer_transform` を参照しない。

これはクライアント buffer が transform を指定した時、その window だけが回転・反転して見える要因になり得る。全画面の反転とは症状が違う可能性があるが、Wayland surface の描画仕様として補う必要がある。

### 4. 複数 display で同じ Vulkan plane を選ぶ可能性を確認する

[`create_output()`](../src/vulkan.rs#L281-L310) は各 display で「その display をサポートする最初の plane」を選ぶが、以前の出力で使った plane を避ける記録はない。Vulkan の display surface は単一 display plane を表すため、複数モニターでは display ごとの `planeIndex` と `displayMode` をログに出し、選択が重複していないか調べる。

これはマルチ出力の誤表示候補であり、左右反転を単独で説明する確証ではない。

### 5. shader transform と Vulkan presentation transform の値を分けて記録する

Axial は shader に `OutputInfo.transform` を渡し、swapchain には `caps.current_transform` を `pre_transform` として指定する（[`src/vulkan.rs`](../src/vulkan.rs#L315-L395)）。Vulkan の surface transform は presentation engine 側の変換契約を表すので、shader 側の output transform と値・座標系を混同しない。両方の実値を記録し、同じ回転や mirror を二重適用していないか実機で確認する。

Khronos の仕様では、direct display surface は plane と mode を指定し、swapchain の `preTransform` が surface の `currentTransform` と異なる場合、presentation engine が変換する。詳細: [Vulkan `VkDisplaySurfaceCreateInfoKHR`](https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#VkDisplaySurfaceCreateInfoKHR)、[Vulkan `VkSwapchainCreateInfoKHR`](https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#VkSwapchainCreateInfoKHR)、[surface transform の意味](https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#VkSurfaceTransformFlagBitsKHR)。

## Axial の描画を安定させる実装手順

1. **座標空間を名前と型で分ける。** 少なくとも workspace logical、output logical、physical swapchain pixel、client buffer pixel、presentation surface transform を区別する。
2. **変換を一方向ずつ定義する。** `logical_to_output` と `output_to_logical` を別関数にし、inverse 関係を保つ。pixel center を含めて整数座標の `-1` が必要な箇所を一箇所にまとめる。
3. **surface sampling に buffer transform を加える。** output transform と client surface の buffer transform を独立に適用し、buffer transform 後の論理サイズを window geometry に使う。
4. **4隅に方向ラベルを入れた非正方形パターンで確認する。** 左上 A、右上 B、左下 C、右下 D と中心に非対称の矢印を描く。2x3 または 3x5 の CPU 側期待値と shader 結果を比較すれば、左右・上下反転、90/270の取り違え、転置を区別できる。
5. **切り分けは一つの出力から始める。** まず Normal / 1 monitor で buffer→shader→copy の結果を確認し、次に回転、次に複数 display を有効にする。SHM buffer の左上・右上に異なる色を置き、scanout image の同じ角を読む。
6. **frame ごとの値を記録する。** connector 名、display handle、plane index、display mode、surface extent、`currentTransform`、swapchain `preTransform`、Axial output transform、dispatch extent を同じログ行に出す。
7. **Wayland output と画面内容を同時に検証する。** output transform をクライアントへ通知するだけでは画面画素は変わらない。shader の transform と `wl_output` の transform が一致しているか確認する。Jay のように output transform の integration screenshot test を用意する。

この順序なら、出力全体の反転、クライアント window だけの反転、複数出力の plane 競合を別々に判定できる。修正時には変換テーブルと4隅の期待値を同じ場所に置き、どの座標からどの座標への式かコメントで明記する。

## 現時点での結論

描画全体を組み直す前に、まず実機の `AXIAL_OUTPUT_LAYOUT` と Vulkan surface/caps の実値を記録して、単一出力の非対称パターンで反転がどの段階から現れるか確定する。静的レビューで確実に拾えたのは、mirror + 90/270 分岐の対応違いと Wayland `buffer_transform` の未適用である。ただし前者は現在の設定経路から指定できず、後者は通常は個別 window の表示に影響するため、今回の全画面症状をこれだけで説明しない。
