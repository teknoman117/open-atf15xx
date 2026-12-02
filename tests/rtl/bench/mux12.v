module mux12(input clk, input [11:0] d, input [3:0] sel, output reg y);
  reg [11:0] rd; reg [3:0] rs;
  wire [15:0] pd = {{4{1'b0}}, rd};
  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= pd[rs];
  end
endmodule
