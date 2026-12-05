// Tri-states (spec F7.4.2a): Z assigned in an always block
module ioalways(input clk, input oe, input [3:0] x, inout [3:0] io, output reg [3:0] seen);
  reg [3:0] r, drv;
  always @(posedge clk) begin r <= x; seen <= io; end
  always @* if (oe) drv = r; else drv = 4'bz;
  assign io = drv;
endmodule
