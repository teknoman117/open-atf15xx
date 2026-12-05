// Tri-states (spec F7.4.2a): two drivers on one inout bus (one buffer per pin: enabled when
// either is, data the OR of the enabled), read back into registers
module iobus2(input clk, input rd0, input rd1, input wr, inout [3:0] d, output [3:0] q);
  reg [3:0] r0, r1;
  always @(posedge clk) if (wr) begin r0 <= d; r1 <= ~d; end
  assign d = rd0 ? r0 : 4'bz;
  assign d = rd1 ? r1 : 4'bz;
  assign q = r0 ^ r1;
endmodule
