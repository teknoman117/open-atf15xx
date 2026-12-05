// constant outputs, an output that is an input, an output nothing drives, an unused input
module constout(input a, input unused, output zero, output one, output same, output inv, output floating);
  assign zero = 1'b0;
  assign one = 1'b1;
  assign same = a;
  assign inv = ~a;
endmodule
