// Don't-cares (spec sim/03 E1c): an x in a case default, plain and behind a register (which is
// undefined after it has loaded one and defined again after the next load), an x that another
// input settles (y & 0), and a state machine whose unused state is left open
module dontcare(input clk, input rst, input [1:0] s, input [3:0] d, input g,
                output reg y, output reg q, output z, output reg [1:0] st, output reg o);
  always @* case (s) 2'd0: y = d[0]; 2'd1: y = d[1]; 2'd2: y = d[2]; default: y = 1'bx; endcase
  always @(posedge clk) q <= y;
  assign z = y & g;
  always @(posedge clk)
    if (rst) st <= 2'd0;
    else case (st) 2'd0: st <= d[0] ? 2'd1 : 2'd0; 2'd1: st <= 2'd2; 2'd2: st <= 2'd0; default: st <= 2'bxx; endcase
  always @* case (st) 2'd0: o = d[1]; 2'd1: o = d[2]; 2'd2: o = d[3]; default: o = 1'bx; endcase
endmodule
