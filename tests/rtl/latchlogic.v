// a latch with an asynchronous set, a latch enable made by logic, a register that feeds its own clock enable
module latchlogic(input g1, input g2, input s, input d, input clk, output reg l, output reg m, output reg e);
  always @* if (s) l = 1'b1; else if (g1) l = d;
  always @* if (g1 & ~g2) m = d;
  always @(posedge clk) if (~e | d) e <= d;
endmodule
