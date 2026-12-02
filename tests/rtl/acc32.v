module acc32(input clk, input [31:0] x, output reg [31:0] q);
  reg [31:0] rx;
  always @(posedge clk) begin
    rx <= x;
    q <= q + rx;
  end
endmodule
