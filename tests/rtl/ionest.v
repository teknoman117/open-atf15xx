// Tri-states (spec F7.4.2a): a Z behind another branch of a conditional (a multiplexer of a
// tri-state value: the pin is driven for sel = 0 and 1 and released otherwise)
module ionest(input [1:0] sel, input a, input b, inout io, output y);
  assign io = sel == 2'd0 ? a : sel == 2'd1 ? b : 1'bz;
  assign y = io;
endmodule
