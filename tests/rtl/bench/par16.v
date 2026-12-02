module par16(input clk, input [15:0] d, output reg p);
  reg [15:0] rd;
  always @(posedge clk) begin
    rd <= d;
    p <= ^rd;
  end
endmodule
