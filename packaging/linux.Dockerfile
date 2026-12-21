FROM rust:1.100-bookworm AS build
COPY --from=ghcr.io/astral-sh/uv:0.11.29@sha256:eb2843a1e56fd9e30c7276ce1a52cba86e64c7b385f5e3279a0e08e02dd058fc /uv /usr/local/bin/uv
RUN apt-get update && apt-get install -y --no-install-recommends \
    squashfs-tools patchelf pkg-config libasound2-dev libfontconfig1-dev libwayland-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev libzstd-dev \
    libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
    libclang-dev libudev-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
ARG CHANNEL
ARG VERSION
ENV CARGO_INCREMENTAL=0
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo fetch --locked --target x86_64-unknown-linux-gnu && \
    cargo build --locked --release -p itinavis-ui -p itinavis-cli && \
    uv run packaging/build.py plugins --release && \
    uv run packaging/build.py package --channel "$CHANNEL" && \
    mkdir /out && cp target/packages/Itinavis-"$VERSION"-"$CHANNEL"-x86_64-unknown-linux-gnu.AppImage* /out/

FROM scratch
COPY --from=build /out/ /
