// Motion-controller peripheral for an 8-bit multiplexed bus (8051 style: ALE latches the low
// address byte from the data bus), ATF1504AS-PLCC44 in the original board's pinout.
//
// A Verilog port of the user's CUPL design `atf1504as-motioncontroller` (motioncontroller.pld,
// revision 01, 2022-12-30); every equation is the CUPL one, in the same order. Active-low pins
// are named *_n; INT_n is open collector (it only ever drives low).
//
// Bus interface (address = the latched A[3:0]):
//   read  A = 0: D[3:0] = the synchronised inputs I[3:0]
//   read  A = 1: D[7] timebase interrupt, D[5] quadrature edge seen, D[4] quadrature direction,
//                D[3:0] input-changed flags; the end of this read clears them all
//   write A = 0: each 1 bit in D[7:0] clears that output O[i]
//   A[3:2] = 11: SCC_CS_n is low (chip select of the serial controller)
// Timebase: CLK / 120 / 2000 (12 MHz -> 100 kHz -> 50 Hz); each period sets every O[i] and the
// timebase interrupt. INT_n is low while the timebase interrupt or any input-changed flag is set.
module motioncontroller (
  (* LOC = "1" *)  input  RST,
  (* LOC = "2" *)  input  WR_n,
  (* LOC = "44" *) input  RD_n,
  (* LOC = "41" *) input  ALE,
  (* LOC = "43" *) input  CLK,
  (* LOC = "39" *) output SCC_CS_n,
  (* LOC = "40" *) output INT_n,
  (* LOC = "4 5 6 7 8 9 11 12" *)      inout  [7:0] D,
  (* LOC = "13 14 16 17 18 19 20 21" *) output [7:0] A,
  (* LOC = "24 25 26 27 28 29 31 32" *) output [7:0] O,
  (* LOC = "33 34 36 37" *)             input  [3:0] I
);
  wire WR = ~WR_n;
  wire RD = ~RD_n;

  // strobes delayed by one clock (edge detection)
  reg RD_EDGE, WR_EDGE;
  always @(posedge CLK or posedge RST)
    if (RST) {RD_EDGE, WR_EDGE} <= 2'b00;
    else {RD_EDGE, WR_EDGE} <= {RD, WR};

  // the lower address bus: transparent latches of the data bus while ALE is high
  reg [7:0] addr;
  always @*
    if (RST) addr = 8'h00;
    else if (ALE) addr = D;
  assign A = addr;

  assign SCC_CS_n = ~(addr[3] & addr[2]);  // [A3..0]:'b'11xx

  // input changed events: latch (transparent while CLK is high), two flip-flops, edge flags
  reg [3:0] INPUT_LATCH, INPUT_SYNC, INPUT_EDGE, INPUT_CHANGED;
  always @*
    if (RST) INPUT_LATCH = 4'h0;
    else if (CLK) INPUT_LATCH = I;
  always @(posedge CLK or posedge RST)
    if (RST) begin
      INPUT_SYNC <= 4'h0;
      INPUT_EDGE <= 4'h0;
    end else begin
      INPUT_SYNC <= INPUT_LATCH;
      INPUT_EDGE <= INPUT_SYNC;
    end

  // the end of a read of address 1
  wire Input_Clear = (addr[3:0] == 4'd1) & ~RD & RD_EDGE;

  always @(posedge CLK or posedge RST)
    if (RST) INPUT_CHANGED <= 4'h0;
    else INPUT_CHANGED <= (INPUT_EDGE ^ INPUT_SYNC) | ({4{~Input_Clear}} & INPUT_CHANGED);

  // quadrature decoder on I[1:0]
  reg QUAD_EDGE, QUAD_DIR;
  always @(posedge CLK or posedge RST)
    if (RST) QUAD_EDGE <= 1'b0;
    else QUAD_EDGE <= (INPUT_EDGE[0] ^ INPUT_SYNC[0]) | (INPUT_EDGE[1] ^ INPUT_SYNC[1]) | (~Input_Clear & QUAD_EDGE);
  always @(posedge CLK or posedge RST)
    if (RST) QUAD_DIR <= 1'b0;
    else if ((INPUT_EDGE[0] ^ INPUT_SYNC[0]) | (INPUT_EDGE[1] ^ INPUT_SYNC[1]))
      // the .pld says `INPUT_EDGE0 $ INPUT_SYNC0 $ INPUT_SYNC0 $ INPUT_SYNC1` (= EDGE0 ^ SYNC1);
      // CUPL 5.0a compiled that line to INPUT_EDGE1 ^ INPUT_SYNC0 (its .tt2: QUAD_DIR.REG), which
      // is what the built board does and what this port reproduces (README, "Equations")
      QUAD_DIR <= INPUT_EDGE[1] ^ INPUT_SYNC[0];

  // timebase, divide by 120 (12 MHz to 100 kHz): counts 0..119; reaching 120 resets it
  // asynchronously, as in the CUPL design
  reg [6:0] DIVIDER;
  wire Divider_TC_sync = DIVIDER == 7'd119;
  wire Divider_TC_comb = DIVIDER == 7'd120;
  wire divider_ar = RST | Divider_TC_comb;  // [DIVIDER6..0].AR
  always @(posedge CLK or posedge divider_ar)
    if (divider_ar) DIVIDER <= 7'd0;
    else DIVIDER <= DIVIDER + 7'd1;

  // divide by 2000 (100 kHz to 50 Hz), counting on the divider's terminal count
  reg [10:0] TIMEBASE;
  wire Timebase_TC_sync = (TIMEBASE == 11'd1999) & Divider_TC_sync;
  wire Timebase_TC_comb = TIMEBASE == 11'd2000;
  wire timebase_ar = RST | Timebase_TC_comb;  // [TIMEBASE10..0].AR
  always @(posedge CLK or posedge timebase_ar)
    if (timebase_ar) TIMEBASE <= 11'd0;
    else if (Divider_TC_sync) TIMEBASE <= TIMEBASE + 11'd1;

  reg TIMEBASE_INT;
  always @(posedge CLK or posedge RST)
    if (RST) TIMEBASE_INT <= 1'b0;
    else TIMEBASE_INT <= Timebase_TC_sync | (~Input_Clear & TIMEBASE_INT);

  // outputs: set by the timebase, a write of 1 to bit i at address 0 clears O[i]
  reg [7:0] out;
  wire wr_start = (addr[3:0] == 4'd0) & WR & ~WR_EDGE;
  always @(posedge CLK or posedge RST)
    if (RST) out <= 8'h00;
    else out <= {8{Timebase_TC_sync}} | (~({8{wr_start}} & D) & out);
  assign O = out;

  // bus outputs
  wire [7:0] dout = ({8{addr[3:0] == 4'd0}} & {4'b0000, INPUT_SYNC})
                  | ({8{addr[3:0] == 4'd1}} & {TIMEBASE_INT, 1'b0, QUAD_EDGE, QUAD_DIR, INPUT_CHANGED});
  assign D = RD ? dout : 8'bz;

  wire INT = TIMEBASE_INT | (|INPUT_CHANGED);
  assign INT_n = INT ? 1'b0 : 1'bz;
endmodule
