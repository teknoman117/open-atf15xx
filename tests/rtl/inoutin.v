// an inout used only as an input, an inout always driven, a vector with a descending and an ascending range
module inoutin(inout a, inout b, input [0:3] u, input [7:4] v, output [3:0] y);
  assign b = ~a;
  assign y = {u[0], u[3], v[7], v[4]};
endmodule
