#!/bin/sh
# OpenPLC Runtime 4 and Editor 4, headless, in Docker (Volume 2, Chapter 19).
#
#   ./openplc.sh image     build the editor's command line into an image,
#                          from the editor's Linux AppImage (downloaded once)
#   ./openplc.sh runtime   start the runtime, on port 8443 of the `plc` network
#   ./openplc.sh upload    compile `cell-sequence` and upload it; the runtime
#                          starts the program, which polls the twin at
#                          host.docker.internal:5020
#   ./openplc.sh restart   restart the runtime: the program starts afresh
#   ./openplc.sh logs      the runtime's log, without its INFO lines
#   ./openplc.sh stop      stop and remove the runtime
#
# Tested with Editor 4.3.2 and Runtime 4.3.1 on Docker Desktop for macOS
# (arm64). On Linux, give the runtime container `--add-host
# host.docker.internal:host-gateway`, or put the twin's address in the
# project's remote device.
set -eu

EDITOR_VERSION=4.3.2
ARCH=$(uname -m)
case "$ARCH" in
  arm64|aarch64) APPIMAGE="OpenPLC.Editor-$EDITOR_VERSION-ARM64.AppImage" ;;
  *) APPIMAGE="OpenPLC.Editor-$EDITOR_VERSION.AppImage" ;;
esac
HERE=$(cd "$(dirname "$0")" && pwd)
WORK="$HERE/.work"
# The runtime's first user, created on the first upload. Change both for
# anything but a bench.
CREDENTIALS=${OPENPLC_CREDENTIALS:-openplc:openplc}

cli() {
  docker run --rm --network plc -e OPENPLC_CREDENTIALS="$CREDENTIALS" \
    -v "$WORK:/work" openplc-editor-cli:$EDITOR_VERSION \
    /opt/openplc-editor/open-plc-editor --no-sandbox --cli "$@"
}

case "${1:-}" in
  image)
    mkdir -p "$WORK/image"
    if [ ! -f "$WORK/image/editor.AppImage" ]; then
      curl -fL -o "$WORK/image/editor.AppImage" \
        "https://github.com/Autonomy-Logic/openplc-editor/releases/download/v$EDITOR_VERSION/$APPIMAGE"
    fi
    cp "$HERE/Dockerfile.cli" "$WORK/image/Dockerfile"
    docker build -t openplc-editor-cli:$EDITOR_VERSION "$WORK/image"
    ;;
  runtime)
    docker network create plc 2>/dev/null || true
    docker run -d --name openplc-runtime --network plc -p 8443:8443 \
      --cap-add=SYS_NICE --cap-add=SYS_RESOURCE \
      ghcr.io/autonomy-logic/openplc-runtime:latest
    ;;
  upload)
    project=${2:-cell-sequence}
    rm -rf "${WORK:?}/$project"
    mkdir -p "$WORK"
    cp -R "$HERE/$project" "$WORK/$project"
    cli upload "/work/$project" --target "OpenPLC Runtime v4" \
      --host openplc-runtime --create-user --yes 2> "$WORK/upload.log"
    ;;
  restart)
    docker restart openplc-runtime
    ;;
  logs)
    docker logs openplc-runtime 2>&1 | grep -v '\[INFO\]'
    ;;
  stop)
    docker rm -f openplc-runtime
    ;;
  *)
    sed -n '2,20p' "$0"
    exit 2
    ;;
esac
