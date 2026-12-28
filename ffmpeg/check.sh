#!/bin/bash
# Compares the small FFmpeg with a full one (on the PATH) on every kind of sound and picture PDM lets it read.
# usage (Git Bash): ffmpeg/check.sh     after ffmpeg/build.sh
cd "$(dirname "$0")/../target/ffmpeg" && rm -rf try && mkdir try && cd try || exit 1; F=$(command -v ffmpeg); OWN=../ffmpeg.exe
m() { local o=${!#}; "$F" -y -nostdin -loglevel error -f lavfi -i testsrc=size=640x360:rate=25:duration=2 -f lavfi -i sine=duration=2 "$@" > /dev/null 2>&1 || echo "FAIL  can't make $o"; }
v() { m -map 0:v "$@"; }; a() { m -map 1:a "$@"; }; P="-pix_fmt yuv420p"; G="-movflags frag_keyframe+empty_moov"
m -c:v libx264 $P -c:a aac h264.mp4 & m -c:v libx264 $P -c:a aac h264.ts & m -c:v libx265 $P -c:a ac3 hevc.ts & m -c:v mpeg2video -c:a mp2 mpeg2.ts & v -c:v libx264 $P $G h264_f.mp4 & v -c:v libx265 $P -tag:v hvc1 $G hevc_f.mp4 & v -c:v libsvtav1 $P $G av1_f.mp4 & wait
v -c:v libsvtav1 $P av1.webm & v -c:v libvpx -b:v 500k vp8.webm & v -c:v libvpx-vp9 vp9.webm & v -c:v libvpx-vp9 -pix_fmt yuv420p10le -profile:v 2 vp9_10.webm & a -c:a aac $G a.m4a & a -c:a aac a.aac & a -c:a libmp3lame a.mp3 & a -c:a ac3 a.ac3 & a -c:a eac3 a.eac3 & a -c:a flac a.flac & a -c:a libopus a.ogg & a -c:a libopus o.webm & wait
W="-protocol_whitelist file -format_whitelist mov,mp4,mpegts,matroska,webm,aac,mp3,ac3,eac3,flac,ogg"
join() { local x=$1 o=$2 i="" n=0 k=""; shift 2; for f in "$@"; do i="$i $W -i $f"; k="$k -map $n"; n=$((n + 1)); done; case $o in *.mp4 | *.m4a) k="$k -dn -sn -c copy -movflags +faststart" ;; *) k="$k -dn -sn -c copy" ;; esac; "$x" -y -nostdin -loglevel error $i $k "$o" > /dev/null 2>&1; }
sum() { "$F" -v error -i "$1" -map 0 -f hash - 2>&1 | grep -v ' @ '; ffprobe -v error -show_entries stream=codec_name,codec_tag_string,width,pix_fmt:format=duration -of csv=p=0 "$1" 2>/dev/null; }
t() { local n=$1 o=$2; shift 2; join $OWN "own_$n.$o" "$@"; local r=$?; join "$F" "full_$n.$o" "$@"; local q=$?; if [ $r = 0 ] && [ $q = 0 ] && [ "$(sum "own_$n.$o")" = "$(sum "full_$n.$o")" ]; then echo "ok    $* -> $o"; elif [ $r != 0 ] && [ $q != 0 ]; then echo "ok    $* -> $o (neither can)"; else echo "FAIL  $* -> $o ($r, full $q)"; fi; }
n=0; for o in mp4 mkv; do for s in h264.mp4 h264.ts hevc.ts mpeg2.ts "h264_f.mp4 a.m4a" "hevc_f.mp4 a.m4a" "av1_f.mp4 a.m4a" "av1.webm a.m4a" "vp8.webm a.ogg" "vp9.webm a.m4a" "vp9.webm o.webm" "vp9_10.webm a.m4a" "h264.ts a.aac" "h264_f.mp4 a.ac3"; do n=$((n + 1)); t $n $o $s & done; wait; done
for o in m4a mka; do for s in a.m4a a.aac a.mp3 a.ac3 a.eac3 a.flac a.ogg o.webm; do n=$((n + 1)); t $n $o $s & done; wait; done
