#!/usr/bin/env bash
# What a drawn film (docs/store, Film) holds, for those who cannot play it:
# its length, loudness, waveform and a sheet with a still a second.
set -euo pipefail
for f in "${1:?usage: tools/film_facts.sh FOLDER}"/*.mp4; do
    ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,duration -of csv=p=0 "$f"
    ffmpeg -hide_banner -nostats -i "$f" -vn -af ebur128=peak=true:framelog=quiet -f null - 2>&1 | grep -E '^ +(I|LRA|Peak):'
    # The same code and take must give the same sound.
    ffmpeg -v error -i "$f" -vn -f md5 -
    ffmpeg -v error -y -i "$f" -vf 'fps=1,scale=480:-2,tile=6x10' -frames:v 1 -update 1 "${f%.mp4}-sheet.jpg"
    ffmpeg -v error -y -i "$f" -lavfi showwavespic=s=1600x300:split_channels=0 -frames:v 1 -update 1 "${f%.mp4}-wave.png"
done
