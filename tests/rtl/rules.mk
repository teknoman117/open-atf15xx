# Shared rules of the RTL test corpora: every tests/rtl/<corpus>/Makefile describes its designs
# and includes this file.
#
# A corpus Makefile sets, before the include:
#   DESIGNS        the designs (NAME.v in the corpus directory, top module NAME)
#   NAME_PARTS     the parts to fit NAME on (default: DEFAULT_PARTS)
#   NAME_ACF       a constraints file, relative to the corpus directory (atf15xx-tool build -c)
#   NAME_EQUIV     extra tools/sim/equiv.py arguments for NAME
#   NAME_SRC       another source file (absolute path), NAME_TOP another top module
#
# Variables for a run (make VAR=VALUE):
#   GOAL           atf15xx-tool build --optimize: area (the tool's default), density or speed
#   OUT            output directory (default: .scratch/rtl/<corpus>, -<goal> appended with GOAL)
#   PARTS          one part list for every design instead of their own
#   BUILD_FLAGS    more atf15xx-tool build arguments
#   EQUIV_FLAGS    equiv.py arguments for every check (default: --timeout 60 --depth 30)
#   CHECK_TIMEOUT  wall-clock limit of one check, in seconds (default 180)
#   TOOL, PYTHON   the tool (default: $(CARGO_TARGET_DIR)/release/atf15xx-tool) and Python
#
# Targets: build (every design on its parts), check (build, then equiv.py against the source),
# NAME (one design: build and check), clean. build and check end by writing OUT/results.md and
# OUT/results.json (tools/flow/rtl_summary.py); check fails if a design that fits fails its check.
# A design that does not fit a part is a result, not an error: each run records the tool's exit
# status in OUT/NAME-PART/build.status and its output in build.log, the check's in check.log.

RTL_ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))/../..)
CORPUS := $(notdir $(CURDIR))
CARGO_TARGET_DIR ?= $(RTL_ROOT)/target
TOOL ?= $(CARGO_TARGET_DIR)/release/atf15xx-tool
PYTHON ?= python3
GOAL ?=
OUT ?= $(RTL_ROOT)/.scratch/rtl/$(CORPUS)$(if $(GOAL),-$(GOAL))
DEFAULT_PARTS ?= ATF1502AS-PLCC44 ATF1504AS-PLCC44 ATF1508AS-PLCC84
PARTS ?=
BUILD_FLAGS ?=
EQUIV_FLAGS ?= --timeout 60 --depth 30
CHECK_TIMEOUT ?= 180
# a fixed date in the outputs, so that rebuilds compare byte for byte
STAMP := Mon Nov 24 10:00:00 2026

parts_of = $(or $(PARTS),$($(1)_PARTS),$(DEFAULT_PARTS))
src_of = $(or $($(1)_SRC),$(CURDIR)/$(1).v)
top_of = $(or $($(1)_TOP),$(1))
acf_of = $(if $($(1)_ACF),$(CURDIR)/$($(1)_ACF))
# a run directory is NAME-PART (every part name starts with ATF)
name_of = $(firstword $(subst -ATF, ,$(1)))
part_of = ATF$(word 2,$(subst -ATF, ,$(1)))

RUNS := $(foreach d,$(DESIGNS),$(foreach p,$(call parts_of,$(d)),$(d)-$(p)))
BUILT := $(RUNS:%=$(OUT)/%/build.status)
CHECKED := $(RUNS:%=$(OUT)/%/check.log)

.PHONY: build check clean $(DESIGNS)
.DEFAULT_GOAL := check

build: $(BUILT)
	@$(PYTHON) $(RTL_ROOT)/tools/flow/rtl_summary.py $(OUT) $(RUNS)

check: $(CHECKED)
	@$(PYTHON) $(RTL_ROOT)/tools/flow/rtl_summary.py --check $(OUT) $(RUNS)

clean:
	rm -rf $(OUT)

.SECONDEXPANSION:

$(DESIGNS): $$(foreach p,$$(call parts_of,$$@),$(OUT)/$$@-$$(p)/check.log)

$(OUT)/%/build.status: $$(call src_of,$$(call name_of,$$*)) $$(call acf_of,$$(call name_of,$$*)) $(wildcard $(TOOL))
	@mkdir -p $(@D)
	@echo "build $*"
	@$(TOOL) build $(call src_of,$(call name_of,$*)) --top $(call top_of,$(call name_of,$*)) \
	    -d $(call part_of,$*) $(if $(call acf_of,$(call name_of,$*)),-c $(call acf_of,$(call name_of,$*))) \
	    $(if $(GOAL),--optimize $(GOAL)) --timestamp "$(STAMP)" --emit-tt2 $(BUILD_FLAGS) \
	    -o $(@D) > $(@D)/build.log 2>&1; echo $$? > $@

$(OUT)/%/check.log: $(OUT)/%/build.status
	@echo "check $*"
	@t=$(call top_of,$(call name_of,$*)); d=$(@D); \
	if [ -f $$d/$$t.jed ]; then \
	  dev=$$($(PYTHON) -c 'import json, sys; print(json.load(open(sys.argv[1]))["device"])' $$d/$$t.pins.json); \
	  SIM_NO_BUILD=1 timeout $(CHECK_TIMEOUT) $(PYTHON) $(RTL_ROOT)/tools/sim/equiv.py $$d/$$t.jed \
	    --device $$dev --verilog $(call src_of,$(call name_of,$*)) --top $$t --fit $$d/$$t.fit \
	    --work $$d/equiv $(EQUIV_FLAGS) $($(call name_of,$*)_EQUIV) > $@.tmp 2>&1; \
	  echo "exit $$?" >> $@.tmp; mv $@.tmp $@; \
	else echo "RESULT: not fitted" > $@; fi
