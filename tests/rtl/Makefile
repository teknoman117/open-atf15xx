# The RTL test designs, and how each is built and checked. One Makefile, run by
# `cargo test -p atf15xx-tool --test rtl -- --ignored` (atf15xx-tool/tests/rtl.rs) or directly with make
# (tests/rtl/README.md).
#
# Each design is NAME.v in this directory (top module NAME), built with atf15xx-tool on each of its
# parts and its fit checked against its source with tools/sim/equiv.py:
#   NAME_PARTS     the parts (default: DEFAULT_PARTS)
#   NAME_ACF       a constraints file in this directory (atf15xx-tool build -c)
#   NAME_SRC       the design whose Verilog file and top module this one is built from, with
#                  constraints of its own (default: NAME itself). A design with a fixed pinout is
#                  the same Verilog with another constraints file, never a copy of the source
#   NAME_NOFIT     parts NAME is known not to fit (still built: fitting there is an improvement,
#                  failing elsewhere a regression)
#   NAME_EQUIV     extra equiv.py arguments
#
# Variables for a run (make VAR=VALUE):
#   GOAL           atf15xx-tool build --optimize: area (the tool's default), density or speed
#   OUT            output directory (default .scratch/rtl, -GOAL appended with GOAL)
#   DESIGNS        a subset of the designs;  PARTS  one part list for every design
#   BUILD_FLAGS    more atf15xx-tool build arguments
#   EQUIV_FLAGS    equiv.py arguments for every check (default --timeout 60 --depth 30)
#   CHECK_TIMEOUT  wall-clock limit of one check in seconds (default 180)
#   TOOL, PYTHON   the tool (default $(CARGO_TARGET_DIR)/release/atf15xx-tool, target/ when unset)
#                  and Python
#
# Targets: check (the default: build and check every run), build, NAME (one design), runs (one
# line per run: NAME-PART and fit or nofit, for the test runner), sim (cargo build of the
# simulator the checks use, before them), clean, and every run's files:
# OUT/NAME-PART/build.status (the tool's exit status; a design that does not fit is a recorded
# result, not a make error), build.log, check.log (only a check that reached a result; a crash
# leaves check.log.crash and fails, so that the next run checks again). build and check end with OUT/results.md and
# results.json (tools/flow/rtl_summary.py); check fails if a design that fits fails its check.

# --- the designs -----------------------------------------------------------------------------

# features of the flow: registers with set and reset, latches, tri-states, two clocks, wide counters,
# a user design (spi); on DEFAULT_PARTS unless listed
FEATURES := cmpreg counter4 counter16 counter64 decoder fsm latchsr mix mux16cmp8 parity \
            shift32 spi tribus twoclk
counter64_PARTS := ATF1508AS-PLCC84 ATF1508AS-TQFP100
mux16cmp8_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
spi_PARTS := ATF1504AS-PLCC44
shift32_NOFIT := ATF1502AS-PLCC44
# both use the JTAG pins as I/O: never program these images on the bench
counter64_ACF := counter64.acf
spi_ACF := spi.acf
# the flip-flop with asynchronous set and reset: Verilog simulates it otherwise than any
# synthesis when one is released while the other is held (tools/sim/srcsim.py)
latchsr_EQUIV := --source-assume 'not (s and r)'

# tri-states in every shape the Verilog can have (spec F7.4.2a; `tribus` above is the plain
# one): several drivers on a pin, a multiplexer of tri-state values, a Z in a case statement or
# from an always block,
# an internal bus, inout ports through a submodule, a pin read while its registered enable is off,
# a tri-state pin's level assigned to other pins
TRISTATE := ioplain iobus2 ionest iocase ioalways iowire iosub ioout2 ioregoe iocopy
$(foreach d,$(TRISTATE),$(eval $(d)_PARTS := ATF1504AS-PLCC44))
iobus2_PARTS := ATF1502AS-PLCC44 ATF1504AS-PLCC44

# where Verilog and the device part ways, or the importer has to choose (log 05, 2026-12-05):
# clocks and resets made by logic, elaboration (generate, parameters, functions), a memory,
# multiply and divide, signed arithmetic, open drain, latches with logic on their controls,
# inouts used as inputs or always driven, constant and undriven outputs, a set-dominant
# flip-flop, don't-cares (x). Each is proven, and simulated from its source (tools/sim/srcsim.py)
BOUNDARY := clkforms genfn mem4x2 mul3 signed4 opendrain latchlogic inoutin inoutcopy constout setdom dontcare
$(foreach d,$(BOUNDARY),$(eval $(d)_PARTS := ATF1504AS-PLCC44))
setdom_EQUIV := --source-assume 'not (s and r)'

# the parametric benchmark (docs/plan/structural.md E5): registered compares, muxes, adders,
# accumulators, loadable counters, parity trees and decoders of several widths (the logic between
# input and output registers is what the mapping decides) and routing stress (rnd*: sums of
# pseudo-random products over many inputs, so that blocks run short of UIM inputs); each on the
# smallest of ATF1502AS-PLCC44 / ATF1504AS-TQFP100 / ATF1508AS-TQFP100 whose I/O pins hold its
# ports and the next larger one; fitter changes are compared on it under GOAL=area and density
BENCH := acc8 acc16 acc24 acc32 add8 add12 add16 add20 cmp6 cmp8 cmp10 cmp12 cmp16 cmp20 \
         cmp22 cmp24 cnt8 cnt16 cnt24 dec3 dec4 dec5 mux8 mux12 mux16 mux24 mux32 par8 par16 \
         par24 par32 rnd16x12 rnd20x10 rnd36x20 rnd40x20 rnd40x20p5l5 rnd40x20p6l4 rnd44x16 \
         rnd44x16p6l4 rnd48x12p6l4 rnd56x20 rnd56x20p6l4 rnd60x16 rnd60x16p6l5
acc8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
acc16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
acc24_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
acc32_PARTS := ATF1508AS-TQFP100
add8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
add12_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
add16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
add20_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cmp6_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
cmp8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
cmp10_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
cmp12_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
cmp16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cmp20_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cmp22_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cmp24_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cnt8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
cnt16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
cnt24_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
dec3_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
dec4_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
dec5_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
mux8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
mux12_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
mux16_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
mux24_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
mux32_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
par8_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
par16_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
par24_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
par32_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd16x12_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
rnd20x10_PARTS := ATF1502AS-PLCC44 ATF1504AS-TQFP100
rnd36x20_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd40x20_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd40x20p5l5_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd40x20p6l4_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd44x16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd44x16p6l4_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd48x12p6l4_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
rnd56x20_PARTS := ATF1508AS-TQFP100
rnd56x20p6l4_PARTS := ATF1508AS-TQFP100
rnd60x16_PARTS := ATF1508AS-TQFP100
rnd60x16p6l5_PARTS := ATF1508AS-TQFP100
add20_NOFIT := ATF1504AS-TQFP100

# mixed designs: counters, compares, arithmetic, shifters, muxes, decoders and control in one
# design each, as real designs have them (a UART, a timer, PWM channels, an ALU slice, FIFO
# control, an oscillator, a stepper controller, a CRC, a display clock, a quadrature decoder);
# fitter changes are judged on these, not on single structures
MIXED := uart_tx uart_rx timer16 pwm3 alu8 fifo_ctl nco12 stepper crc16 bcdclock quadpos
$(foreach d,$(MIXED),$(eval $(d)_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100))

# the Verilog designs of the silicon bench (tools/silicon: check.sh programs most of them and
# exercises them on the chip; the experiments in tools/silicon/bench use the others). Their pins
# are the bench's wiring (LOC attributes), their part the bench's.
SILICON := vacc8 vaccr vblink vblink_slow vce3 vcnt20 vcnt40 vcount vedges vinreg vcopy voe1 voecnt vpol vtri vxor
$(foreach d,$(SILICON),$(eval $(d)_PARTS := ATF1508AS-PLCC84))

# designs with a fixed pinout, as a board fixes it: the Verilog of a design above (NAME.v) with
# two constraints files, NAME.acf without pins (the run NAME) and NAME_pinned.acf with every
# port bound to a pin (the run NAME_pinned; the pinout of a fit, tools/flow/pins_to_acf.py)
PINNED := cmp16_pinned acc16_pinned alu8_pinned uart_rx_pinned timer16_pinned stepper_pinned quadpos_pinned mux32_pinned
cmp16_pinned_PARTS := ATF1504AS-TQFP100
acc16_pinned_PARTS := ATF1508AS-TQFP100
alu8_pinned_PARTS := ATF1508AS-TQFP100
uart_rx_pinned_PARTS := ATF1508AS-TQFP100
timer16_pinned_PARTS := ATF1504AS-TQFP100
stepper_pinned_PARTS := ATF1504AS-TQFP100
quadpos_pinned_PARTS := ATF1508AS-TQFP100
mux32_pinned_PARTS := ATF1504AS-TQFP100
$(foreach d,$(PINNED),$(eval $(d)_ACF := $(d).acf)$(eval $(d)_SRC := $(d:_pinned=))$(eval $(d:_pinned=)_ACF := $(d:_pinned=).acf))

DESIGNS ?= $(FEATURES) $(TRISTATE) $(BOUNDARY) $(BENCH) $(MIXED) $(SILICON) $(PINNED)

# --- the rules -------------------------------------------------------------------------------

RTL := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
ROOT := $(abspath $(RTL)/../..)
CARGO_TARGET_DIR ?= $(ROOT)/target
TOOL ?= $(CARGO_TARGET_DIR)/release/atf15xx-tool
PYTHON ?= python3
GOAL ?=
OUT ?= $(ROOT)/.scratch/rtl$(if $(GOAL),-$(GOAL))
DEFAULT_PARTS ?= ATF1502AS-PLCC44 ATF1504AS-PLCC44 ATF1508AS-PLCC84
PARTS ?=
BUILD_FLAGS ?=
EQUIV_FLAGS ?= --timeout 60 --depth 30
CHECK_TIMEOUT ?= 180
# the simulator the checks use (tools/sim/equiv.py), and SIM_BUILT=1 when the caller (the RTL
# tests) has brought it up to date
SIM ?= $(CARGO_TARGET_DIR)/release/atf15xx-sim
SIM_BUILT ?=
# a fixed date in the outputs, so that rebuilds compare byte for byte
STAMP := Mon Nov 24 10:00:00 2026

parts_of = $(or $(PARTS),$($(1)_PARTS),$(DEFAULT_PARTS))
acf_of = $(if $($(1)_ACF),$(RTL)/$($(1)_ACF))
# the design a run's Verilog file and top module come from
src_of = $(or $($(1)_SRC),$(1))
# a run is NAME-PART (every part name starts with ATF)
name_of = $(firstword $(subst -ATF, ,$(1)))
part_of = ATF$(word 2,$(subst -ATF, ,$(1)))

RUNS := $(foreach d,$(DESIGNS),$(foreach p,$(call parts_of,$(d)),$(d)-$(p)))

.PHONY: build check runs clean sim $(DESIGNS)
.DEFAULT_GOAL := check

build: $(RUNS:%=$(OUT)/%/build.status)
	@$(PYTHON) $(ROOT)/tools/flow/rtl_summary.py $(OUT) $(RUNS)

check: $(RUNS:%=$(OUT)/%/check.log)
	@$(PYTHON) $(ROOT)/tools/flow/rtl_summary.py --check $(OUT) $(RUNS)

runs:
	@$(foreach r,$(RUNS),echo "$(r) $(if $(filter $(call part_of,$(r)),$($(call name_of,$(r))_NOFIT)),nofit,fit)";)

clean:
	rm -rf $(OUT)

# the simulator the checks use (tools/sim/equiv.py runs $(CARGO_TARGET_DIR)/release/atf15xx-sim),
# brought up to date once per make run
sim:
	$(if $(SIM_BUILT),@true,@cd $(ROOT) && cargo build --release -q -p atf15xx-sim)

.SECONDEXPANSION:

$(DESIGNS): $$(foreach p,$$(call parts_of,$$@),$(OUT)/$$@-$$(p)/check.log)

$(OUT)/%/build.status: $(RTL)/$$(call src_of,$$(call name_of,$$*)).v $$(call acf_of,$$(call name_of,$$*)) $(wildcard $(TOOL))
	@mkdir -p $(@D)
	@echo "build $*"
	@$(TOOL) build $(RTL)/$(call src_of,$(call name_of,$*)).v --top $(call src_of,$(call name_of,$*)) -d $(call part_of,$*) \
	    $(if $(call acf_of,$(call name_of,$*)),-c $(call acf_of,$(call name_of,$*))) \
	    $(if $(GOAL),--optimize $(GOAL)) --timestamp "$(STAMP)" --emit-tt2 $(BUILD_FLAGS) \
	    -o $(@D) > $(@D)/build.log 2>&1; echo $$? > $@

$(OUT)/%/check.log: $(OUT)/%/build.status $(ROOT)/tools/sim/equiv.py $(wildcard $(SIM)) | sim
	@echo "check $*"
	@n=$(call src_of,$(call name_of,$*)); d=$(@D); \
	if [ -f $$d/$$n.jed ]; then \
	  dev=$$($(PYTHON) -c 'import json, sys; print(json.load(open(sys.argv[1]))["device"])' $$d/$$n.pins.json); \
	  SIM_NO_BUILD=1 timeout $(CHECK_TIMEOUT) $(PYTHON) $(ROOT)/tools/sim/equiv.py $$d/$$n.jed \
	    --device $$dev --verilog $(RTL)/$$n.v --top $$n --fit $$d/$$n.fit --work $$d/equiv \
	    $(EQUIV_FLAGS) $($(call name_of,$*)_EQUIV) > $@.tmp 2>&1; \
	  echo "exit $$?" >> $@.tmp; \
	  if grep -q '^RESULT:' $@.tmp; then mv $@.tmp $@; \
	  else mv $@.tmp $@.crash; echo "check $* crashed (no RESULT line), see $@.crash" >&2; exit 1; fi; \
	else echo "RESULT: not fitted" > $@; fi
