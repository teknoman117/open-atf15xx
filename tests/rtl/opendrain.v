// open drain: driven low or released
module opendrain(input a, input b, output y, inout w);
  assign y = a ? 1'bz : 1'b0;
  assign w = (a & b) ? 1'b0 : 1'bz;
endmodule
