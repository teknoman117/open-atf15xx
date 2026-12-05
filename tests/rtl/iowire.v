// Tri-states (spec F7.4.2a): an internal tri-state bus (no pin). The device has none: its
// readers get the OR of the enabled drivers
module iowire(input e1, input e2, input a, input b, output y);
  wire bus;
  assign bus = e1 ? a : 1'bz;
  assign bus = e2 ? b : 1'bz;
  assign y = bus;
endmodule
