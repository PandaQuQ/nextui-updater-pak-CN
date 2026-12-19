#!/bin/bash

set -euo pipefail

DIST_DIR="dist"
PAK_DIR_NAME="Updater.pak"
UPDATER_BINARY="target/aarch64-unknown-linux-gnu/release/nextui-updater-rs"
ZIP_FILE="nextui-updater-pak.zip"
PAKZ_FILE="nextui.updater.pakz"
PLATFORMS=(tg5040 tg5050 my355 h700)

rm -rf "${DIST_DIR}" "${ZIP_FILE}" "${PAKZ_FILE}" "${PAK_DIR_NAME}.zip"

for PLATFORM in "${PLATFORMS[@]}"; do
    UPDATER_DIR="${DIST_DIR}/Tools/${PLATFORM}/${PAK_DIR_NAME}"
    mkdir -p "${UPDATER_DIR}"

    cp "${UPDATER_BINARY}" "${UPDATER_DIR}/nextui-updater"
    cp "pak.json" "${UPDATER_DIR}/pak.json"

    LAUNCH_SCRIPT="${UPDATER_DIR}/launch.sh"
    cat > "${LAUNCH_SCRIPT}" <<EOF
#!/bin/sh

cd \$(dirname "\$0")
:> logs.txt

while : ; do

./nextui-updater 2>&1 >> logs.txt

[[ \$? -eq 5 ]] || break

done

EOF
    chmod +x "${LAUNCH_SCRIPT}"
done

# Multi-platform archive extracted at SD root (used by NextUI-CN makefile as
# nextui.updater.pakz and by CN self-update).
(cd "${DIST_DIR}" && zip -r "../${ZIP_FILE}" .)
cp "${ZIP_FILE}" "${PAKZ_FILE}"

# Bare pak archive kept for backwards compatibility (identical across aarch64 platforms).
(cd "${DIST_DIR}/Tools/tg5040/${PAK_DIR_NAME}" && zip -r "../../../../${PAK_DIR_NAME}.zip" .)
