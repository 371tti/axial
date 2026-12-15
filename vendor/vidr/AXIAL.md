# Axial 用 vidr

[vidr 0.1.3](https://github.com/ml-rust/vidr/tree/d233443e4453fc2798d9c2e3d80bfca58d072738) の crates.io 配布物からライブラリと README を収録。Apache-2.0。Cargo.toml は README の位置を変更し、同梱しない example の指定を削除した。

#14 の 640×360、30 fps、12 Mbps で dav1d が先頭フレームを拒否した。
Vulkan Video の AV1 レート制御にデバイスの量子化範囲を渡し、可能な場合は全フレーム種別の最小 QIndex を 1 以上にする。
変更箇所は src/vulkan の encode/encoder.rs、encode/rate.rs、gap.rs。
上流でこの下限を指定できるようになれば配布版へ戻せる。
