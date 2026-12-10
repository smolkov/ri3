# What ci/package-container.sh builds the Debian package in: Debian 13
# (trixie) with all that is to be downloaded. Nothing of a dependency runs
# here, as here is a network: it is only fetched.
FROM debian:trixie

RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        ca-certificates curl git rustup \
        build-essential pkg-config dpkg-dev libudev-dev libinput-dev libseat-dev \
        libgbm-dev libdrm-dev libxkbcommon-dev libwayland-dev libegl-dev \
        libpixman-1-dev libpam0g-dev libpulse-dev libclang-dev \
    && rustup toolchain install stable --profile minimal \
    && rustup default stable

COPY . /build
WORKDIR /build
RUN git config --global --add safe.directory /build \
    && cargo fetch --locked \
    && mv "$(ci/fetch-tool.sh cargo-deb /opt)" /opt/cargo-deb \
    && cargo fetch --locked --manifest-path /opt/cargo-deb/Cargo.toml

# With --network none, and the directory for the package at /out.
CMD ["sh", "-euc", "cargo install --locked --offline --path /opt/cargo-deb --root /usr/local && CARGO_NET_OFFLINE=true ci/package.sh && cp target/debian/*.deb target/debian/SHA256SUMS /out/"]
