// Mixed design: quadrature decoder with a 10-bit up/down position counter, an index-pulse
// capture register and two programmable-limit flags.
module quadpos(input clk, input rst, input qa, input qb, input idx, input [9:0] limit, output [9:0] pos, output reg [9:0] cap, output reg over, output reg err);
  reg [1:0] sa, sb;
  reg si;
  reg [9:0] p;
  wire step = sa[1] ^ sa[0] ^ sb[1] ^ sb[0];
  wire up = sa[1] ^ sb[0];
  always @(posedge clk)
    if (rst) begin sa <= 0; sb <= 0; si <= 0; p <= 0; cap <= 0; over <= 0; err <= 0; end
    else begin
      sa <= {sa[0], qa}; sb <= {sb[0], qb}; si <= idx;
      if (step) p <= up ? p + 10'd1 : p - 10'd1;
      if (si) cap <= p;
      over <= p > limit;
      err <= (sa[1] ^ sa[0]) && (sb[1] ^ sb[0]);
    end
  assign pos = p;
endmodule
