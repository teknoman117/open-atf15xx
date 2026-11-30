# The open-atf150x toolchain in one image: Yosys (pinned, cloned and built here) with the
# synth_atf15xx plugin installed, atf15xx-tool, atf15xx-sim, fit1502/fit1504/fit1508, and OpenOCD
# for programming. Build it from a checkout with the prjbureau submodule (the fuse database the
# tools' tables are generated from):
#
#   git submodule update --init
#   docker build -t open-atf150x .
#   docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x \
#       atf15xx-tool build design.v -d ATF1508AS-PLCC84 -o out
#   docker run --rm --device /dev/bus/usb -v "$PWD":/work -w /work open-atf150x \
#       atf15xx-tool program out/design.jed --part ATF1508AS-PLCC84
#
# Target `dev` adds what the repository's checks and experiments run on, at pinned versions:
# Rust, Verilator, Icarus Verilog, z3, boolector, Python with prjbureau's packages, and wine for
# the vendor fitters (mounted from the host, never in the image). Run it with the checkout at
# /work: cargo builds into .scratch/docker/target, wine uses .scratch/docker/wine.
#
#   docker build --target dev -t open-atf150x-dev .
#   docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x-dev \
#       python3 tools/sim/equiv.py out/design.jed --device P1508C84 --verilog design.v --top design
#
# Yosys: v0.71, tag commit b4c586fd37d0ec61bb38fc1a85fd6a2fde48fcd1 (ISC licence). Verilator:
# v5.054, tag commit bbb60a403932a9f695cb6ff001ceb73de6ad9234. OpenOCD: Ubuntu 24.04's 0.12.

FROM ubuntu:24.04 AS yosys-build
ARG DEBIAN_FRONTEND=noninteractive
ARG YOSYS_TAG=v0.71
ARG YOSYS_COMMIT=b4c586fd37d0ec61bb38fc1a85fd6a2fde48fcd1
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential clang lld cmake bison flex gawk git make ca-certificates pkg-config python3 \
      libreadline-dev tcl-dev libffi-dev libfl-dev zlib1g-dev \
 && rm -rf /var/lib/apt/lists/*
# Yosys >= 0.6x builds with CMake (presets in CMakePresets.json)
RUN git clone --branch ${YOSYS_TAG} --depth 1 --recurse-submodules --shallow-submodules \
      https://github.com/YosysHQ/yosys /src/yosys \
 && cd /src/yosys && test "$(git rev-parse HEAD)" = "${YOSYS_COMMIT}" \
 && cmake --preset release -DCMAKE_INSTALL_PREFIX=/opt/yosys -DYOSYS_WITH_PYTHON=OFF \
 && cmake --build build-rel --parallel "$(nproc)" \
 && cmake --install build-rel \
 && /opt/yosys/bin/yosys -V

# the workspace and the plugin, against that Yosys
FROM ubuntu:24.04 AS build
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl git libreadline8t64 tcl libffi8 zlib1g libfl2 python3 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=yosys-build /opt/yosys /opt/yosys
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
ENV PATH="/opt/yosys/bin:/root/.cargo/bin:${PATH}"
WORKDIR /src
COPY . .
RUN test -f external/prjbureau/database.json \
      || { echo "external/prjbureau is empty: run git submodule update --init first" >&2; exit 1; } \
 && cargo build --release -p atf15xx-tool -p atf15xx-sim -p atf15xx-fit \
 && tools/yosys-plugin/build.sh

# the toolchain (the default target)
FROM ubuntu:24.04 AS toolchain
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends libreadline8t64 tcl libffi8 zlib1g libfl2 python3 \
      openocd \
 && rm -rf /var/lib/apt/lists/*
COPY --from=yosys-build /opt/yosys /opt/yosys
COPY --from=build /src/target/release/atf15xx-tool /src/target/release/atf15xx-sim \
     /src/target/release/fit1502 /src/target/release/fit1504 \
     /src/target/release/fit1508 /usr/local/bin/
COPY --from=build /src/tools/yosys-plugin/atf15xx.so /opt/yosys/share/yosys/plugins/atf15xx.so
ENV PATH="/opt/yosys/bin:${PATH}"
WORKDIR /work

# Verilator for the dev target, pinned
FROM ubuntu:24.04 AS verilator-build
ARG DEBIAN_FRONTEND=noninteractive
ARG VERILATOR_TAG=v5.054
ARG VERILATOR_COMMIT=bbb60a403932a9f695cb6ff001ceb73de6ad9234
RUN apt-get update \
 && apt-get install -y --no-install-recommends git ca-certificates autoconf flex bison help2man \
      perl python3 make g++ libfl2 libfl-dev zlib1g-dev \
 && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --branch "$VERILATOR_TAG" https://github.com/verilator/verilator /src/verilator \
 && cd /src/verilator && test "$(git rev-parse HEAD)" = "$VERILATOR_COMMIT" \
 && autoconf && ./configure --prefix=/opt/verilator \
 && make -j"$(nproc)" && make install

# the development image: the toolchain and what the checks, the vendor oracle and prjbureau's
# fuzzers run on; state that must persist lives in the mounted checkout's .scratch/docker
FROM toolchain AS dev
ARG DEBIAN_FRONTEND=noninteractive
RUN dpkg --add-architecture i386 \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl git make pkg-config perl \
      iverilog z3 boolector \
      python3-bitarray python3-pytest python3-venv \
      wine wine32:i386 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=verilator-build /opt/verilator /opt/verilator
RUN curl -sSf https://sh.rustup.rs \
      | RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo sh -s -- -y --profile minimal -c rustfmt -c clippy \
 && chmod -R a+rX /opt/rustup /opt/cargo
ENV RUSTUP_HOME=/opt/rustup \
    PATH="/opt/verilator/bin:/opt/cargo/bin:${PATH}" \
    CARGO_HOME=/work/.scratch/docker/cargo \
    CARGO_TARGET_DIR=/work/.scratch/docker/target \
    HOME=/work/.scratch/docker/home \
    WINEPREFIX=/work/.scratch/docker/wine \
    WINEARCH=win32 WINEDEBUG=-all \
    VENDOR=/vendor \
    PYTHONPATH=/work/external/prjbureau \
    PYTHONDONTWRITEBYTECODE=1
WORKDIR /work

# `docker build .` builds the toolchain
FROM toolchain
