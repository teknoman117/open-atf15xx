// Silicon test of an accumulator (spec F2.8 row 6a, F9.15): 8 bits, the addend made of two
// pins (b0 = P81, b1 = P80): 0x00, 0x62, 0x9d or 0xff. No reset: the registers are 0 after
// programming. All 8 registers are read back over boundary scan (bench/exp_vacc8.py). This is
// the design that showed a T flip-flop cannot have a product term on its XOR (2026-12-02): the
// fit then, proven against the simulators, added wrongly on the chip.
module vacc8((* LOC = "2" *) input clk, (* LOC = "81" *) input b0, (* LOC = "80" *) input b1,
             (* LOC = "4" *) output top, (* LOC = "5" *) output low);
  reg [7:0] q;
  wire [7:0] b = {b1, b0, b0, b1, b1, b1, b0, b1};
  always @(posedge clk) q <= q + b;
  assign top = q[7];
  assign low = q[0];
endmodule
