module par32(input clk, input [31:0] d, output reg p);
  reg [31:0] rd;
  always @(posedge clk) begin
    rd <= d;
    p <= ^rd;
  end
endmodule
