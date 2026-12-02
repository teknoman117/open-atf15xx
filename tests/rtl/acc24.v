module acc24(input clk, input [23:0] x, output reg [23:0] q);
  reg [23:0] rx;
  always @(posedge clk) begin
    rx <= x;
    q <= q + rx;
  end
endmodule
