// inout ports that are always driven: by an input (one net with it) and by an inverter of
// another inout; read by other logic
module inoutcopy(input a, input c, inout io, inout io2, output y);
  assign io = a;
  assign io2 = ~io;
  assign y = io & c;
endmodule
