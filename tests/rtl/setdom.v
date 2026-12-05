// set dominates reset; a synchronous reset under an enable; an enable under a synchronous reset
module setdom(input clk, input s, input r, input en, input d, output reg a, output reg b, output reg c);
  always @(posedge clk or posedge s or posedge r) if (s) a <= 1'b1; else if (r) a <= 1'b0; else a <= d;
  always @(posedge clk) if (en) begin if (r) b <= 1'b0; else b <= d; end
  always @(posedge clk) if (r) c <= 1'b0; else if (en) c <= d;
endmodule
