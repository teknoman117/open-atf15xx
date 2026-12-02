module add20(input clk, input [19:0] a, input [19:0] b, output reg [20:0] s);
  reg [19:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    s <= ra + rb;
  end
endmodule
