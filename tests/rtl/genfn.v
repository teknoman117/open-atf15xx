// Elaboration: a generate loop, parameters, a function, a submodule with a parameter
module genfn_bit #(parameter INV = 0) (input clk, input d, output reg q);
  always @(posedge clk) q <= INV ? ~d : d;
endmodule
module genfn #(parameter W = 4) (input clk, input [W-1:0] d, output [W-1:0] q, output p);
  function par(input [W-1:0] x); integer i; begin par = 0; for (i = 0; i < W; i = i + 1) par = par ^ x[i]; end endfunction
  genvar k;
  generate for (k = 0; k < W; k = k + 1) begin : g
    genfn_bit #(.INV(k % 2)) u(clk, d[k], q[k]);
  end endgenerate
  assign p = par(d);
endmodule
