# image with the nightly-toolchain and cargo-fuzz, which is used by ClusterFuzzLite to build the
# fuzz targets of fuzz/ (tag v1)
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:6072f424973a05557fb93f96fd4ea6472278fe6b585a73843d363d24cad951de

# sqlite is linked by diesel of ainari_common
RUN apt-get update && apt-get install -y --no-install-recommends libsqlite3-dev

COPY . $SRC/ainari
WORKDIR $SRC/ainari
COPY .clusterfuzzlite/build.sh $SRC/
