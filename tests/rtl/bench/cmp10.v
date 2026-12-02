module cmp10(input clk, input [9:0] a, input [9:0] b, output reg eq, output reg lt);
  reg [9:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
