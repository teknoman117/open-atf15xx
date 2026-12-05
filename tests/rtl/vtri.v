// Silicon test (spec F7.4.2a): tri-states that are not one buffer straight on a pin.
// e1 = P81 (bench D4), e2 = P80 (D5), a = P1 (D8), b = P2 (D9).
// P4 (D2): two drivers, e1 ? a and e2 ? b: released when neither is on, the OR of the enabled
//          data otherwise (both on with different data is a conflict in the source).
// P5 (D3): a Z in a case: released for {e2, e1} = 0, else a, b, a ^ b.
module vtri((* LOC = "81" *) input e1, (* LOC = "80" *) input e2, (* LOC = "1" *) input a, (* LOC = "2" *) input b,
            (* LOC = "4" *) output p4, (* LOC = "5" *) output reg p5);
  assign p4 = e1 ? a : 1'bz;
  assign p4 = e2 ? b : 1'bz;
  always @* case ({e2, e1})
    2'd0: p5 = 1'bz;
    2'd1: p5 = a;
    2'd2: p5 = b;
    default: p5 = a ^ b;
  endcase
endmodule
