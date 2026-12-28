#!/bin/bash
# Builds the small FFmpeg that is inside PDM: it only joins sound and picture, without converting them.
# usage (Git Bash): ffmpeg/build.sh     needs GCC (MinGW-w64), GNU make, curl and gpg. Writes target/ffmpeg/ffmpeg.exe.
# The source is FFmpeg's own release, unchanged. Nothing here enables GPL or non-free parts, so the result is under LGPL 2.1 or later.
set -e
VERSION=9.1 SHA=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
cd "$(dirname "$0")/.."; mkdir -p target/ffmpeg; cd target/ffmpeg; T=ffmpeg-$VERSION.tar.xz
[ -f $T ] || curl -fsSL -o $T https://ffmpeg.org/releases/$T
echo "$SHA *$T" | sha256sum -c -; rm -rf ffmpeg-$VERSION build; tar -xf $T; cd ffmpeg-$VERSION; mkdir tmp; export TMPDIR=tmp   # built in its own folder, because MinGW's make doesn't know Git Bash's paths
./configure --target-os=mingw32 --arch=x86_64 --extra-version=PDM --enable-small --disable-debug --disable-doc --disable-autodetect --disable-network --disable-x86asm --disable-everything \
  --disable-ffplay --disable-ffprobe --disable-avdevice --disable-swscale --enable-w32threads --disable-pthreads \
  --enable-protocol=file --enable-demuxer=mov,mpegts,matroska,aac,mp3,ac3,eac3,flac,ogg --enable-muxer=mp4,ipod,matroska,matroska_audio \
  --enable-parser=aac,aac_latm,ac3,av1,flac,h264,hevc,mpeg4video,mpegaudio,mpegvideo,opus,vorbis,vp8,vp9 \
  --enable-bsf=aac_adtstoasc,av1_frame_merge,extract_extradata,h264_mp4toannexb,hevc_mp4toannexb,vp9_superframe,vp9_superframe_split \
  --enable-decoder=h264,hevc,vp8,vp9,aac,aac_latm,mp3float,ac3,eac3 \
  --extra-cflags="-ffunction-sections -fdata-sections" --extra-ldflags="-static -Wl,--gc-sections -Wl,--no-insert-timestamp -Wl,--dynamicbase -Wl,--nxcompat -Wl,--high-entropy-va"
make -j8 ffmpeg.exe > make.log 2>&1 || { tail -30 make.log; exit 1; }
cp ffmpeg.exe ..; ls -l ../ffmpeg.exe; ../ffmpeg.exe -hide_banner -L | head -3
