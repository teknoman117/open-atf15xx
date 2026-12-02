module acc8(input clk, input [7:0] x, output reg [7:0] q);
  reg [7:0] rx;
  always @(posedge clk) begin
    rx <= x;
    q <= q + rx;
  end
endmodule
