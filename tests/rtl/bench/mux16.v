module mux16(input clk, input [15:0] d, input [3:0] sel, output reg y);
  reg [15:0] rd; reg [3:0] rs;
  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= rd[rs];
  end
endmodule
