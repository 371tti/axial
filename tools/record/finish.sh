#!/usr/bin/env bash
# Assemble the README previews and overview without transcoding the individual clips.
set -euo pipefail
cd "$1"
montage=(focus zoom pan carry resize swap minimize restore fill move split)
printf "file 'file:%s.mp4'\n" "${montage[@]}" |
    ffmpeg -v error -y -protocol_whitelist file,pipe -f concat -safe 0 -i pipe:0 \
        -c copy -movflags +faststart axial-controls.mp4

# Use full color for the desktop tour, which spans several smooth zooms.
ffmpeg -v error -y -i axial-demo.mp4 -vf "fps=20,scale=896:-2:flags=lanczos" \
    -c:v libwebp_anim -quality 83 -loop 0 axial-demo.webp
ffmpeg -v error -y -i axial-mcp.mp4 -filter_complex \
    "fps=15,scale=960:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle" \
    -loop 0 axial-mcp.gif

mkdir -p screenshots
ffmpeg -v error -y -ss 5.1 -i axial-mcp.mp4 -frames:v 1 screenshots/mcp-cursors.png

# Show the action, not the shared starting layout, before playback.
mkdir -p posters
for video in *.mp4; do
    case "$video" in
        axial-demo.mp4) at=35.22 ;;
        axial-controls.mp4|focus.mp4) at=2.9 ;;
        axial-mcp.mp4) at=5.1 ;;
        focus-visible.mp4|move.mp4|call.mp4) at=3.5 ;;
        zoom.mp4) at=2.7 ;;
        split.mp4|vertical.mp4|info.mp4) at=4.9 ;;
        *) at=2.1 ;;
    esac
    ffmpeg -v error -y -ss "$at" -i "$video" -frames:v 1 -vf scale=960:-2 \
        -c:v libwebp -quality 82 "posters/${video%.mp4}.webp"
done
