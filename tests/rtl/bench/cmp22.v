module cmp22(input clk, input [21:0] a, input [21:0] b, output reg eq, output reg lt);
  reg [21:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
