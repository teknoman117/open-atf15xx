# The end-to-end corpus: small designs, each exercising features of the Verilog flow (registers
# with set/reset, latches, tri-states, two clocks, wide compares and counters, a user design),
# fitted on the parts below and checked against their source (tests/rtl/rules.mk).

DESIGNS := cmpreg cmpwide counter16 counter4 counter64 decoder fsm latchsr mix mux16 parity \
           shift32 spi tribus twoclk

# every design on ATF1502AS-PLCC44, ATF1504AS-PLCC44 and ATF1508AS-PLCC84 (DEFAULT_PARTS), except:
cmpwide_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
counter64_PARTS := ATF1508AS-PLCC84 ATF1508AS-TQFP100
mux16_PARTS := ATF1504AS-TQFP100 ATF1508AS-TQFP100
spi_PARTS := ATF1504AS-PLCC44

# constraints (both use the JTAG pins as I/O: never program these images on the bench)
counter64_ACF := counter64.acf
spi_ACF := spi.acf

include ../rules.mk
