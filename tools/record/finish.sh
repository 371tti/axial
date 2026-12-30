#!/usr/bin/env bash
# Assemble the README previews and overview without transcoding the individual clips.
set -euo pipefail
cd "$1"
montage=(zoom pan carry resize focus swap minimize restore fill move split)
printf "file 'file:%s.mp4'\n" "${montage[@]}" |
    ffmpeg -v error -y -protocol_whitelist file,pipe -f concat -safe 0 -i pipe:0 \
        -c copy -movflags +faststart axial-controls.mp4

for scene in axial-demo axial-mcp; do
    width=800
    if [[ $scene == axial-mcp ]]; then width=960; fi
    ffmpeg -v error -y -i "$scene.mp4" -filter_complex \
        "fps=15,scale=$width:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle" \
        -loop 0 "$scene.gif"
done

mkdir -p screenshots
ffmpeg -v error -y -ss 4.8 -i split.mp4 -frames:v 1 screenshots/layout-preview.png
ffmpeg -v error -y -ss 5.1 -i axial-mcp.mp4 -frames:v 1 screenshots/mcp-cursors.png
