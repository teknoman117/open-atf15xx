module dec4(input clk, input [3:0] a, input en, output reg [15:0] y);
  reg [3:0] ra; reg ren;
  always @(posedge clk) begin
    ra <= a; ren <= en;
    y <= ren ? (16'b1 << ra) : 16'b0;
  end
endmodule
