// Silicon test of a register's clock enable on the third global clock (GCLK3, P81, bench D4):
// q loads d & g when e1 & e2, else holds; nq = ~q on P5. The enable is a product of two inputs
// and the data a product of two more, so the cheapest cell has the enable on its clock-enable
// product term (as a T flip-flop it would take three terms; tools/silicon/bench/exp_vce3.py
// checks that the fit has the enable, and q on the chip).
module vce3((* LOC = "81" *) input ck, (* LOC = "80" *) input e1, (* LOC = "84" *) input e2,
            (* LOC = "1" *) input d, (* LOC = "2" *) input g,
            (* LOC = "4" *) output reg q, (* LOC = "5" *) output nq);
  always @(posedge ck) if (e1 & e2) q <= d & g;
  assign nq = ~q;
endmodule
