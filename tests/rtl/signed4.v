// Signed arithmetic: arithmetic shift, signed compare, negation, sign extension in a sum
module signed4(input signed [3:0] a, input signed [3:0] b, input [1:0] s, output [3:0] sh, output lt, output [3:0] neg, output [4:0] ext);
  assign sh = a >>> s;
  assign lt = a < b;
  assign neg = -a;
  assign ext = a + b;
endmodule
