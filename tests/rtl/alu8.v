// Mixed design: 8-bit ALU slice. Registered operands, eight operations (add, subtract, the three
// bitwise ones, two shifts, pass), a registered result and the carry, zero, negative and overflow flags.
module alu8(input clk, input [7:0] a, input [7:0] b, input [2:0] op, output reg [7:0] y, output reg c, output reg z, output reg n, output reg v);
  reg [7:0] ra, rb;
  reg [2:0] rop;
  reg [8:0] r;
  always @* begin
    case (rop)
      3'd0: r = {1'b0, ra} + {1'b0, rb};
      3'd1: r = {1'b0, ra} - {1'b0, rb};
      3'd2: r = {1'b0, ra & rb};
      3'd3: r = {1'b0, ra | rb};
      3'd4: r = {1'b0, ra ^ rb};
      3'd5: r = {ra, 1'b0};
      3'd6: r = {ra[0], 1'b0, ra[7:1]};
      default: r = {1'b0, rb};
    endcase
  end
  always @(posedge clk) begin
    ra <= a; rb <= b; rop <= op;
    y <= r[7:0]; c <= r[8]; z <= r[7:0] == 8'd0; n <= r[7];
    v <= (rop == 3'd0) ? (ra[7] == rb[7] && r[7] != ra[7]) : (rop == 3'd1) ? (ra[7] != rb[7] && r[7] != ra[7]) : 1'b0;
  end
endmodule
