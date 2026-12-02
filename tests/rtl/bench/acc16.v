module acc16(input clk, input [15:0] x, output reg [15:0] q);
  reg [15:0] rx;
  always @(posedge clk) begin
    rx <= x;
    q <= q + rx;
  end
endmodule
