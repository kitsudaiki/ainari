#!/bin/bash

# SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

# Builds the images of all components with the tag 'local_test' and saves them in
# temporary_files/ainari_docker_files.tar.
#
# Usage:
#   ./scripts/build_docker_images.sh <debian|nix>
#
# The argument selects the Dockerfiles of dockerfiles/debian_based or dockerfiles/nix_based. The
# nix-based ones are the same as the ones of the CI.

# stop at the first failed build, so the tar-file never contains an older image with the same tag
set -e

BASE="$1"
case "$BASE" in
    debian|nix) ;;
    *) echo "Usage: $0 <debian|nix>"; exit 1 ;;
esac
DOCKERFILES="dockerfiles/${BASE}_based"

# the images of the components are built on this image, which Dockerfile_services uses by default
docker build -f "$DOCKERFILES/Dockerfile_build_base" -t "kitsudaiki/ainari_build_base_$BASE:0.5.0" .

# the same list is used for building and saving, so 'docker save' never references an image, which
# was not built by this script
SERVICES="hanami isekai izakaya miko omamori omikuji onsen ryokan sakura"
IMAGES=()

for target in $SERVICES; do
    docker build -f "$DOCKERFILES/Dockerfile_services" --target "$target" \
        -t "kitsudaiki/$target:local_test" .
    IMAGES+=("kitsudaiki/$target:local_test")
done
docker build -f "$DOCKERFILES/Dockerfile_torii" -t kitsudaiki/torii:local_test .
docker build -f "$DOCKERFILES/Dockerfile_dashboard" -t kitsudaiki/ainari_dashboard:local_test .
IMAGES+=(kitsudaiki/torii:local_test kitsudaiki/ainari_dashboard:local_test)

mkdir -p temporary_files
docker save -o temporary_files/ainari_docker_files.tar "${IMAGES[@]}"
