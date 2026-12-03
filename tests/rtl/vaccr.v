// Silicon test (spec F2.8 row 3, F9.15): an 8-bit accumulator whose two addend pins are
// registered first. The input registers sit in the pins' own macrocells (D from the pad) and
// use no product term, so foldbacks of the adder are hosted there: a foldback host that is a
// fast input register, which the vendor's fits do not have. The addend pins are P4 and P5
// (block A, where the buried cells go, so that the registers can host that block's
// foldbacks); the addend is one clock behind the pins. No output pins: all registers are read
// back over boundary scan (bench/exp_vacc8.py).
module vaccr((* LOC = "2" *) input clk, (* LOC = "4" *) input b0, (* LOC = "5" *) input b1,
             (* LOC = "81" *) output top);
  reg [7:0] q;
  reg r0, r1;
  wire [7:0] b = {r1, r0, r0, r1, r1, r1, r0, r1};
  always @(posedge clk) begin
    r0 <= b0;
    r1 <= b1;
    q <= q + b;
  end
  assign top = q[7];
endmodule
