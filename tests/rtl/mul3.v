// Multiply, divide and modulo by constants of 3-bit values
module mul3(input [2:0] a, input [2:0] b, output [5:0] p, output [2:0] q, output [2:0] m);
  assign p = a * b;
  assign q = a / 3'd3;
  assign m = a % 3'd5;
endmodule
