module mux8(input clk, input [7:0] d, input [2:0] sel, output reg y);
  reg [7:0] rd; reg [2:0] rs;
  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= rd[rs];
  end
endmodule
