// Tri-states (spec F7.4.2a): an output (not inout) with two tri-state drivers
module ioout2(input e1, input e2, input a, input b, output y);
  assign y = e1 ? a : 1'bz;
  assign y = e2 ? b : 1'bz;
endmodule
