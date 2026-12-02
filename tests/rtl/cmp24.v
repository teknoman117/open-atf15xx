module cmp24(input clk, input [23:0] a, input [23:0] b, output reg eq, output reg lt);
  reg [23:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
