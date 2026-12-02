module mux24(input clk, input [23:0] d, input [4:0] sel, output reg y);
  reg [23:0] rd; reg [4:0] rs;
  wire [31:0] pd = {{8{1'b0}}, rd};
  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= pd[rs];
  end
endmodule
