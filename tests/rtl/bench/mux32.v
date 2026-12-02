module mux32(input clk, input [31:0] d, input [4:0] sel, output reg y);
  reg [31:0] rd; reg [4:0] rs;
  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= rd[rs];
  end
endmodule
