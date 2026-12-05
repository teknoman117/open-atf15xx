// Bench design (tools/silicon/bench/exp_vcopy.py, spec F7.4.2a): the level of a tri-state pin
// assigned to another pin. P5 follows P4 whether the design or the board drives P4, and P5 is
// never released
module vcopy((* LOC = "81" *) input oe, (* LOC = "80" *) input d, (* LOC = "4" *) inout io, (* LOC = "5" *) output y);
  assign io = oe ? d : 1'bz;
  assign y = io;
endmodule
