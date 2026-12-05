// Tri-states (spec F7.4.2a): a Z in a case statement, as one branch among driven ones (io) and
// as the default (one). Yosys's tribuf does not look at the $pmux this makes; the flow's
// synthesis script turns such a $pmux into two-way multiplexers first.
module iocase(input [1:0] s, input [3:0] a, input [3:0] b, inout [3:0] io, inout one);
  reg [3:0] d;
  reg e;
  always @* case (s)
    2'd0: d = a;
    2'd1: d = 4'bz;
    2'd2: d = b;
    default: d = a & b;
  endcase
  always @* case (s)
    2'd0: e = a[0];
    2'd1: e = b[0];
    2'd2: e = a[0] ^ b[0];
    default: e = 1'bz;
  endcase
  assign io = d;
  assign one = e;
endmodule
