// Tri-states (spec F7.4.2a): registered data and a registered enable, the pin read while it
// is not driven
module ioregoe(input clk, input dir, input [3:0] x, inout [3:0] io, output reg [3:0] got);
  reg oe; reg [3:0] r;
  always @(posedge clk) begin oe <= dir; r <= x; if (!oe) got <= io; end
  assign io = oe ? r : 4'bz;
endmodule
