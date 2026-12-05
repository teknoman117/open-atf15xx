// Tri-states (spec F7.4.2a): an inout that is always driven, and read back
module ioplain(input a, input b, inout io, output y);
  assign io = a & b;
  assign y = io ^ a;
endmodule
