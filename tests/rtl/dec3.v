module dec3(input clk, input [2:0] a, input en, output reg [7:0] y);
  reg [2:0] ra; reg ren;
  always @(posedge clk) begin
    ra <= a; ren <= en;
    y <= ren ? (8'b1 << ra) : 8'b0;
  end
endmodule
