module par8(input clk, input [7:0] d, output reg p);
  reg [7:0] rd;
  always @(posedge clk) begin
    rd <= d;
    p <= ^rd;
  end
endmodule
