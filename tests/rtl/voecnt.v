// Silicon test (log 06, the vendor's pad feedback): a 2-bit counter on P4/P5 (bench D2/D3)
// whose outputs are enabled by OE1 (P84, bench A5); clock GCLK2 (P2, bench D9 bursts), clear
// P1 (bench D8). The counter reads its registers: with oe = 0 the bench drives the pins and
// the count must not follow them (a fit that feeds the registers back through the pads does).
module voecnt((* LOC = "2" *) input clk, (* LOC = "1" *) input clr, (* LOC = "84" *) input oe,
              (* LOC = "4" *) output p4, (* LOC = "5" *) output p5);
  reg [1:0] q;
  always @(posedge clk or posedge clr)
    if (clr) q <= 2'd0;
    else q <= q + 2'd1;
  assign p4 = oe ? q[0] : 1'bz;
  assign p5 = oe ? q[1] : 1'bz;
endmodule
