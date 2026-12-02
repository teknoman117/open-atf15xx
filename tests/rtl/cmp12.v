module cmp12(input clk, input [11:0] a, input [11:0] b, output reg eq, output reg lt);
  reg [11:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
