#!/bin/sh
# Turns the rendered video into the README GIF with a shared palette.
set -e
cd "$(dirname "$0")"
ffmpeg -y -loglevel error -i out/demo.mp4 \
  -vf "fps=15,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" \
  ../docs/demo.gif
echo "wrote docs/demo.gif ($(wc -c < ../docs/demo.gif | awk '{ printf "%.1f MB", $1 / 1048576 }'))"
