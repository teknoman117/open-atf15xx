// Tri-states (spec F7.4.2a): inout ports through a submodule
module io_pad(input oe, input d, output q, inout pad);
  assign pad = oe ? d : 1'bz;
  assign q = pad;
endmodule
module iosub(input clk, input oe, input d, inout [1:0] pad, output reg [1:0] q);
  wire [1:0] s;
  io_pad p0(.oe(oe), .d(d), .q(s[0]), .pad(pad[0]));
  io_pad p1(.oe(!oe), .d(!d), .q(s[1]), .pad(pad[1]));
  always @(posedge clk) q <= s;
endmodule
