module cmp8(input clk, input [7:0] a, input [7:0] b, output reg eq, output reg lt);
  reg [7:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
