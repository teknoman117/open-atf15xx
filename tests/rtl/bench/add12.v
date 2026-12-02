module add12(input clk, input [11:0] a, input [11:0] b, output reg [12:0] s);
  reg [11:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    s <= ra + rb;
  end
endmodule
