module dec5(input clk, input [4:0] a, input en, output reg [31:0] y);
  reg [4:0] ra; reg ren;
  always @(posedge clk) begin
    ra <= a; ren <= en;
    y <= ren ? (32'b1 << ra) : 32'b0;
  end
endmodule
