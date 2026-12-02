module cmp16(input clk, input [15:0] a, input [15:0] b, output reg eq, output reg lt);
  reg [15:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
