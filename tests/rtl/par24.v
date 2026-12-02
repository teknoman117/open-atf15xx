module par24(input clk, input [23:0] d, output reg p);
  reg [23:0] rd;
  always @(posedge clk) begin
    rd <= d;
    p <= ^rd;
  end
endmodule
