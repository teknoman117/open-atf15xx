// Tri-states (spec F7.4.2a): the level of a tri-state pin assigned to other pins, which are
// driven always and not released with it: by a plain assign, through a module's port, and by
// an always @* block
module iocopy_rd(input i, output o, output reg r);
  assign o = i;
  always @* r = i;
endmodule
module iocopy(input oe, input d, inout io, output y, output y2, output y3);
  assign io = oe ? d : 1'bz;
  assign y = io;
  iocopy_rd u(io, y2, y3);
endmodule
