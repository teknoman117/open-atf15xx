# Simulation / equivalence-checking image for the ATF15xx JED simulator (tools/sim/).
#
# Extends open-atf150x-tools (Yosys 0.33 + yosys-abc + Rust, docker/Dockerfile) with Icarus Verilog,
# SMT solvers, and Verilator built from source at a pinned release (tools/sim/vcompare.py).
#
# Build:  docker build -t open-atf150x-tools docker/ && docker build -t open-atf150x-yosys docker/yosys/ \
#           && docker build -t open-atf150x-sim docker/sim/
# Run:    IMAGE=open-atf150x-sim docker/run.sh <command>   (tools/sim/run.sh does this)

# ---- Verilator from source (pinned) ------------------------------------------------------------
FROM open-atf150x-tools AS verilator-build
ARG DEBIAN_FRONTEND=noninteractive
# v5.054, tag object 76d93f46…, commit bbb60a403932a9f695cb6ff001ceb73de6ad9234
ARG VERILATOR_TAG=v5.054
ARG VERILATOR_COMMIT=bbb60a403932a9f695cb6ff001ceb73de6ad9234
RUN apt-get update \
 && apt-get install -y --no-install-recommends git ca-certificates autoconf flex bison help2man \
        perl python3 make g++ libfl2 libfl-dev zlib1g-dev \
 && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --branch "$VERILATOR_TAG" https://github.com/verilator/verilator /src/verilator \
 && cd /src/verilator \
 && test "$(git rev-parse HEAD)" = "$VERILATOR_COMMIT" \
 && autoconf && ./configure --prefix=/opt/verilator \
 && make -j"$(nproc)" && make install

# ---- the flow's pinned Yosys (docker/yosys, v0.71): tools/sim/vsplit.py elaborates the gold
# Verilog with it, as atf15xx-yosys does (Yosys 0.33 leaves `if (r) q = 0; else if (e) q = d;` a
# plain latch with a reset mux on D, which races when r and e fall together; 0.71 infers the
# async-reset latch, 2026-11-29). Everything else here keeps Yosys 0.33.
FROM open-atf150x-yosys AS yosys-elab

# ---- final image -------------------------------------------------------------------------------
FROM open-atf150x-tools
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends iverilog z3 boolector \
        perl python3 make g++ libfl2 zlib1g libreadline8t64 tcl libffi8 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=verilator-build /opt/verilator /opt/verilator
COPY --from=yosys-elab /opt/yosys /opt/yosys-elab
RUN /opt/yosys-elab/bin/yosys -V
ENV PATH=/opt/verilator/bin:$PATH
RUN verilator --version
