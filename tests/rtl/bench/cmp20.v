module cmp20(input clk, input [19:0] a, input [19:0] b, output reg eq, output reg lt);
  reg [19:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
